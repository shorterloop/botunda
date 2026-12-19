// Test only. Never bind to an external interface or install the certificate.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createServer, request } from 'node:https';
import { request as upstream } from 'node:http';
import { once } from 'node:events';

export async function loopbackTLS(dir, upstreamPort = 3849) {
  const certFile = join(dir, 'localhost.crt');
  const keyFile = join(dir, 'localhost.key');
  execFileSync(process.env.OPENSSL || 'openssl', [
    'req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
    '-subj', '/CN=board.example.org', '-addext', 'subjectAltName=DNS:board.example.org',
    '-keyout', keyFile, '-out', certFile
  ], {stdio: 'ignore'});
  const cert = readFileSync(certFile);
  const proxy = createServer({cert, key: readFileSync(keyFile)}, (req, res) => {
    const forward = upstream({
      hostname: '127.0.0.1', port: upstreamPort, method: req.method,
      path: req.url, headers: req.headers
    }, response => {
      res.writeHead(response.statusCode, response.headers);
      response.pipe(res);
    });
    forward.on('error', () => { res.writeHead(502); res.end(); });
    req.pipe(forward);
  });
  proxy.listen(0, '127.0.0.1');
  await once(proxy, 'listening');
  const port = proxy.address().port;
  return {
    port,
    send: (opts, callback) => request({
      ...opts, port, ca: cert, servername: 'board.example.org'
    }, callback),
    close() { proxy.close(); proxy.closeAllConnections(); }
  };
}
