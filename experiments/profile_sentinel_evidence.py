#!/usr/bin/env python3
"""Measure real local gateway calls and selected evidence, including bridge startup."""
import argparse
import hashlib
from concurrent.futures import ThreadPoolExecutor
from queue import Queue, Empty
from threading import Thread
import json
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import tempfile
import time


def provider():
    for line in sys.stdin:
        request = json.loads(line)
        if 'id' not in request:
            continue
        method = request['method']
        if method == 'initialize':
            result = {'protocolVersion': request['params']['protocolVersion'], 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'evidence-benchmark', 'version': '1'}}
        elif method == 'tools/list':
            result = {'tools': [{'name': 'read_note', 'description': 'Read the fixture note.', 'inputSchema': {'type': 'object', 'properties': {}, 'additionalProperties': False}}]}
        elif method == 'tools/call':
            with Path('provider-calls.log').open('a') as counter:
                counter.write('call\n')
            result = {'content': [{'type': 'text', 'text': 'fixture note'}]}
        else:
            result = {}
        print(json.dumps({'jsonrpc': '2.0', 'id': request['id'], 'result': result}), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--engine', type=Path, required=True)
    parser.add_argument('--calls', type=int, default=100)
    parser.add_argument('--sessions', type=int, default=1)
    parser.add_argument('--schedule', choices=['concurrent', 'round_robin'], default='concurrent')
    parser.add_argument('--seed', type=int, default=17)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--keep-db', type=Path, help='Copy the finished database here for query-plan inspection')
    args = parser.parse_args()
    if args.calls < 1 or args.sessions < 1:
        parser.error('calls and sessions must be positive')
    engine = str(args.engine.resolve())
    random.seed(args.seed)
    durations = []
    per_session = []
    children = []
    sequences = {}
    replies = {}
    with tempfile.TemporaryDirectory(prefix='sentinel-profile-') as root:
        db = Path(root) / 'review.sqlite3'

        def bridge(payload):
            reply = subprocess.run([engine, '--db', str(db)], input=json.dumps(payload), text=True, capture_output=True, timeout=30, check=True)
            message = json.loads(reply.stdout)
            if not message['ok']:
                raise RuntimeError(message)
            return message['data']

        def exchange(child, method, params):
            request_id = sequences.get(child.pid, 0) + 1
            sequences[child.pid] = request_id
            child.stdin.write(json.dumps({'jsonrpc': '2.0', 'id': request_id, 'method': method, 'params': params}) + '\n')
            child.stdin.flush()
            deadline = time.monotonic() + 30
            while True:
                try:
                    line = replies[child.pid].get(timeout=max(0.01, deadline - time.monotonic()))
                except Empty as error:
                    raise TimeoutError('Gateway did not respond within 30 seconds') from error
                if not line:
                    raise RuntimeError('Gateway exited before responding')
                result = json.loads(line)
                if result.get('id') == request_id:
                    if 'error' in result:
                        raise RuntimeError(result)
                    return result['result']
                if time.monotonic() >= deadline:
                    raise TimeoutError('Gateway did not return the matching reply')

        def read_replies(child, queue):
            for line in child.stdout:
                queue.put(line)
            queue.put(None)

        profile = Path(root) / 'profile.json'
        profile.write_text(json.dumps({'server_id': 'evidence-benchmark', 'argv': [sys.executable, str(Path(__file__).resolve()), '--provider'], 'cwd': root, 'pass_env': []}))
        try:
            for _ in range(args.sessions):
                child = subprocess.Popen([engine, '--db', str(db), 'serve', str(profile)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
                children.append(child)
                queue = Queue()
                replies[child.pid] = queue
                Thread(target=read_replies, args=(child, queue), daemon=True).start()
                exchange(child, 'initialize', {'protocolVersion': '2025-11-25', 'capabilities': {}, 'clientInfo': {'name': 'benchmark', 'version': '1'}})
                child.stdin.write(json.dumps({'jsonrpc': '2.0', 'method': 'notifications/initialized'}) + '\n')
                child.stdin.flush()
                exchange(child, 'tools/list', {})
            source = 'gateway:direct:evidence-benchmark'
            review = bridge({'action': 'review', 'server_id': source, 'tool_name': 'read_note'})
            bridge({'action': 'approve', 'server_id': source, 'tool_name': 'read_note', 'expected_sha256': review['sha256'], 'expected_revision': review['revision']})
            def sample(child, count):
                values = []
                for _ in range(count):
                    start = time.perf_counter()
                    exchange(child, 'tools/call', {'name': 'read_note', 'arguments': {}})
                    values.append((time.perf_counter() - start) * 1000)
                return values

            for child in children:
                sample(child, 5)
            started = time.perf_counter()
            if args.schedule == 'concurrent':
                with ThreadPoolExecutor(max_workers=args.sessions) as pool:
                    tasks = [pool.submit(sample, child, args.calls // args.sessions + (index < args.calls % args.sessions))
                             for index, child in enumerate(children)]
                    per_session = [task.result() for task in tasks]
                durations = [duration for session in per_session for duration in session]
            else:
                per_session = [[] for _ in children]
                for index in range(args.calls):
                    session = index % args.sessions
                    values = sample(children[session], 1)
                    per_session[session].extend(values)
                    durations.extend(values)
            elapsed = time.perf_counter() - started
            calls = bridge({'action': 'sentinel_calls'})
            selected = random.choice(calls)['id']
            details = []
            for _ in range(20):
                start = time.perf_counter()
                evidence = bridge({'action': 'sentinel_evidence', 'call_id': selected})
                details.append((time.perf_counter() - start) * 1000)
            audit = bridge({'action': 'verify_audit'})
            invocations = len((Path(root) / 'provider-calls.log').read_text().splitlines())
            expected = args.calls + 5 * args.sessions
            if invocations != expected or not audit.get('ok'):
                raise RuntimeError(f'Expected {expected} invocations and an intact audit chain, got {invocations}, {audit}')
            def percentiles(values):
                return {'p50_ms': statistics.median(values), 'p95_ms': sorted(values)[int((len(values) - 1) * .95)], 'samples': len(values)}
            result = {'engine': engine, 'engine_sha256': hashlib.sha256(Path(engine).read_bytes()).hexdigest(), 'python': platform.python_version(), 'provider_invocations': invocations, 'unexpected_call_failures': 0, 'platform': platform.platform(), 'seed': args.seed, 'sessions': args.sessions, 'schedule': args.schedule, 'elapsed_seconds': elapsed, 'calls_per_second': args.calls / elapsed, 'gateway_round_trip': percentiles(durations), 'detail_with_process_startup': percentiles(details), 'database_bytes': sum(path.stat().st_size for path in Path(root).glob('review.sqlite3*')), 'receipt_available': evidence.get('receipt') is not None, 'audit': audit}
            result['session_round_trip'] = [
                {'session': index + 1, **percentiles(samples)}
                for index, samples in enumerate(per_session) if samples
            ]
            session_tails = [row['p95_ms'] for row in result['session_round_trip']]
            result['session_p95_spread_ms'] = max(session_tails) - min(session_tails)
            if args.keep_db:
                import shutil
                args.keep_db.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(db, args.keep_db)
            args.output.parent.mkdir(parents=True, exist_ok=True)
            args.output.write_text(json.dumps(result, indent=2) + '\n')
            print(json.dumps(result, indent=2))
        finally:
            for child in children:
                child.stdin.close()
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()


if __name__ == '__main__':
    if sys.argv[1:] == ['--provider']:
        provider()
    else:
        main()
