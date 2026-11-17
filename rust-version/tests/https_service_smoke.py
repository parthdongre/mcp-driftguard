from http.client import HTTPSConnection
import json
import os
import pathlib
import secrets
import socket
import ssl
import subprocess
import tempfile
import time

engine = pathlib.Path('rust-version/target/debug/driftguard-rust').absolute()
with tempfile.TemporaryDirectory(prefix='driftguard-https-test-') as temp:
    home = pathlib.Path(temp)
    db, cert, key, secret = [home / name for name in ('guard.sqlite3', 'cert.pem', 'key.pem', 'token')]
    ca_cert, ca_key, csr, extensions = [home / name for name in ('ca.pem', 'ca.key', 'server.csr', 'server.ext')]
    extensions.write_text(
        'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\n'
        'extendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost,IP:127.0.0.1\n'
    )
    subprocess.run(
        ['openssl', 'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
         '-subj', '/CN=DriftGuard test CA', '-addext', 'basicConstraints=critical,CA:TRUE',
         '-addext', 'keyUsage=critical,keyCertSign,cRLSign', '-keyout', ca_key, '-out', ca_cert], check=True, capture_output=True,
    )
    subprocess.run(
        ['openssl', 'req', '-new', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=localhost',
         '-keyout', key, '-out', csr], check=True, capture_output=True,
    )
    subprocess.run(
        ['openssl', 'x509', '-req', '-in', csr, '-CA', ca_cert, '-CAkey', ca_key, '-CAcreateserial',
         '-days', '1', '-extfile', extensions, '-out', cert], check=True, capture_output=True,
    )
    token = secrets.token_urlsafe(32)
    with open(secret, 'w', opener=lambda path,flags: os.open(path,flags,0o600)) as stream:
        stream.write(token)
    with socket.socket() as sock:
        sock.bind(('127.0.0.1',0))
        port = sock.getsockname()[1]
    env = dict(os.environ, DRIFTGUARD_HARNESS_HOME=temp)
    prefix = [engine,'--db',db]
    def bridge(action, **fields):
        p = subprocess.run(prefix,input=json.dumps(dict(action=action,**fields)),capture_output=True,text=True,env=env,check=True)
        assert json.loads(p.stdout)['ok']
    bridge('set_approval_mode',mode='all_eligible')
    bridge('save_gateway_server', server_id='sample', transport='stdio', argv=[str(engine),'sample-server'],
           cwd=temp, pass_env=[])
    server = subprocess.Popen(prefix+['serve','--https',f'127.0.0.1:{port}',cert,key,secret],env=env)
    ctx = ssl.create_default_context(cafile=str(ca_cert))
    last_id = 0
    def http(method, *, message=None, session=None, credential=token, headers=None):
        connection = HTTPSConnection('127.0.0.1',port,context=ctx,timeout=30)
        fields = {'Content-Type':'application/json', 'Accept':'application/json, text/event-stream', **(headers or {})}
        if credential is not None:
            fields['Authorization'] = 'Bearer '+credential
        if session:
            fields['Mcp-Session-Id'] = session
            fields.setdefault('MCP-Protocol-Version','2025-11-25')
        try:
            connection.request(method,'/mcp',body=json.dumps(message) if message is not None else None,headers=fields)
            response=connection.getresponse()
            body=response.read()
            return response.status, response.getheader('Mcp-Session-Id'), json.loads(body) if body else None
        finally:
            connection.close()
    def rpc(method,params,session=None,**options):
        global last_id
        msg = {'jsonrpc':'2.0','method':method,'params':params}
        if method != 'notifications/initialized':
            last_id += 1
            msg['id']=last_id
        return http('POST',message=msg,session=session,**options)
    try:
        for _ in range(60):
            try:
                assert http('GET',credential=None)[0] == 401
                break
            except ConnectionRefusedError:
                if server.poll() is not None: raise
                time.sleep(.1)
        else: raise RuntimeError('HTTPS service did not start')
        status, session, reply = rpc('initialize',{'protocolVersion':'2025-11-25'})
        assert status == 200 and session and reply['result']['protocolVersion']=='2025-11-25'
        assert rpc('notifications/initialized',{},session)[0] == 202
        assert rpc('tools/list',{},session,credential='different-token')[0] == 401
        assert rpc('tools/list',{},session,headers={'Origin':'https://example.invalid'})[0] == 403
        assert rpc('tools/list',{},session,headers={'Host':'example.invalid'})[0] == 403
        assert rpc('tools/list',{},session,headers={'MCP-Protocol-Version':'2025-06-18'})[0] == 400
        assert http('GET',session=session)[0] == 405
        status, _, reply = rpc('tools/list',{},session)
        assert status == 200 and len(reply['result']['tools'])==1, reply
        tool = reply['result']['tools'][0]['name']
        status, other, _ = rpc('initialize',{'protocolVersion':'2025-11-25'})
        assert status == 200 and other != session
        assert rpc('notifications/initialized',{},other)[0] == 202
        assert rpc('tools/call',{'name':tool,'arguments':{}},other)[2]['error']['data']['reason']=='tool_unavailable'
        status, _, reply = rpc('tools/call',{'name':tool,'arguments':{}},session)
        assert status == 200 and 'result' in reply and not reply['result'].get('isError'), reply
        bridge('block_tool_all',server_id='gateway:direct:sample',tool_name='read_sample')
        assert rpc('tools/call',{'name':tool,'arguments':{}},session)[2]['error']['data']['reason']=='tool_blocked'
        assert http('DELETE',session=session)[0] == 204
        assert rpc('tools/list',{},session)[0] == 404
        assert http('DELETE',session=other)[0] == 204
        print('Verified TLS, bearer authentication, local host and origin checks, session isolation, live policy, and session deletion.')
    finally:
        server.terminate()
        server.wait(timeout=10)
