"""Local Messages API fixture for exercising a real Claude Code MCP tool call."""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import subprocess
import threading


def run_client(binary, root, entry, ca, *, expect_tool):
    requests = []
    result_text = "DriftGuard live integration check"

    class Messages(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def do_POST(self):
            if self.path.split("?", 1)[0] != "/v1/messages":
                self.send_error(404)
                return
            body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            requests.append(body)
            tools = [tool["name"] for tool in body.get("tools", [])
                     if tool["name"].startswith("mcp__driftguard__")]
            has_result = any(
                isinstance(part, dict) and part.get("type") == "tool_result"
                and result_text in json.dumps(part)
                for message in body["messages"]
                for part in (message["content"] if isinstance(message["content"], list) else [])
            )
            use_tool = expect_tool and bool(tools) and not has_result
            if use_tool:
                block = {"type": "tool_use", "id": "toolu_fixture", "name": tools[0], "input": {}}
            else:
                block = {"type": "text", "text": "Fixture complete."}

            def event(kind, **fields):
                return f"event: {kind}\ndata: {json.dumps(dict(type=kind, **fields))}\n\n"

            message = {"id": "msg_fixture", "type": "message", "role": "assistant",
                       "model": body["model"], "content": [], "stop_reason": None,
                       "stop_sequence": None, "usage": {"input_tokens": 10, "output_tokens": 1}}
            start = block if use_tool else {"type": "text", "text": ""}
            delta = ({"type": "input_json_delta", "partial_json": "{}"} if use_tool
                     else {"type": "text_delta", "text": block["text"]})
            wire = (
                event("message_start", message=message)
                + event("content_block_start", index=0, content_block=start)
                + event("content_block_delta", index=0, delta=delta)
                + event("content_block_stop", index=0)
                + event("message_delta", delta={"stop_reason": "tool_use" if use_tool else "end_turn",
                                                 "stop_sequence": None}, usage={"output_tokens": 2})
                + event("message_stop")
            ).encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(wire)))
            self.end_headers()
            self.wfile.write(wire)

    config = root / "mcp-config.json"
    config.write_text(json.dumps({"mcpServers": {"driftguard": entry}}))
    with ThreadingHTTPServer(("127.0.0.1", 0), Messages) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        env = {k: v for k, v in os.environ.items()
               if not k.startswith(("CLAUDE_", "ANTHROPIC_", "NODE_"))
               and k.lower() not in {"http_proxy", "https_proxy", "all_proxy"}}
        env.update(
            ca,
            CLAUDE_CONFIG_DIR=str(root),
            ANTHROPIC_BASE_URL=f"http://127.0.0.1:{server.server_port}",
            ANTHROPIC_API_KEY="local-test-key",
            DISABLE_NONESSENTIAL_MODEL_CALLS="1",
            CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1",
        )
        try:
            result = subprocess.run(
                [str(binary), "-p", "Read the fixture note.", "--model", "claude-sonnet-4-6",
                 "--strict-mcp-config", "--mcp-config", str(config), "--setting-sources", "",
                 "--tools", "", "--allowedTools", "mcp__driftguard__*", "--permission-mode", "dontAsk",
                 "--no-session-persistence", "--max-turns", "3", "--output-format", "json"],
                cwd=root, env=env, capture_output=True, text=True, timeout=45,
            )
        finally:
            server.shutdown()
            thread.join()
    assert result.returncode == 0, (result.stdout[-2000:], result.stderr[-1000:])
    assert requests, "Claude did not reach the local model fixture"
    offered = any(tool["name"].startswith("mcp__driftguard__")
                  for req in requests for tool in req.get("tools", []))
    assert offered == expect_tool, "Unexpected MCP catalog in local model request"
    if expect_tool:
        assert any(result_text in json.dumps(req["messages"]) for req in requests), (
            "The real tool result did not reach the local model fixture"
        )
