// C11-87 / C11-53: does a running `beta-marker serve` accept requests that a web page on another site can send?
// A browser sends a cross-site "simple request" (POST, Content-Type text/plain, no custom headers) without a CORS
// preflight. If the server acts on it, any web page the operator visits can change the job file.
// This check is read-only for the job data: it sends op "validate" (a read command) and only looks at the status.
// Usage: node csrf-check.mjs http://127.0.0.1:7878 [token]
const [base = 'http://127.0.0.1:7878', token = ''] = process.argv.slice(2);
const body = JSON.stringify({ project: { schema_version: 1, revision: 0, name: 'csrf-check', records: {} }, command: { op: 'validate' }, user: 'csrf-check', now: 0 });
const auth = token ? { Authorization: `Bearer ${token}` } : {};
async function post(headers) {
  const r = await fetch(`${base}/api/jobdb/request`, { method: 'POST', headers: { ...auth, ...headers }, body });
  return r.status;
}
const crossSite = await post({ 'Content-Type': 'text/plain', Origin: 'https://evil.example', 'Sec-Fetch-Site': 'cross-site', 'Sec-Fetch-Mode': 'no-cors' });
const plainNoOrigin = await post({ 'Content-Type': 'text/plain' });
const sameOriginJson = await post({ 'Content-Type': 'application/json', Origin: base });
const result = { base, crossSiteTextPlain: crossSite, textPlainNoOrigin: plainNoOrigin, sameOriginJson };
console.log(JSON.stringify(result, null, 1));
const accepted = s => s >= 200 && s < 300;
const bad = accepted(crossSite) || accepted(plainNoOrigin);
console.log(bad ? 'FAIL: the server acts on cross-site / text/plain requests (CSRF)' : 'PASS: cross-site and text/plain requests are refused');
process.exitCode = bad ? 1 : 0;
