// Helpers for showing text safely: hide secrets, strip terminal control codes.

const SECRET_KEY = /(token|secret|passw(or)?d|passphrase|api[_-]?key|access[_-]?key|private[_-]?key|_auth|authorization|bearer|credential(?!\.helper|s?\]))/i;
const KNOWN_TOKEN = /\b(sk-|ghp_|gho_|ghs_|github_pat_|glpat-|npm_|xox[abpr]-|AKIA|AIza)[A-Za-z0-9_-]{8,}/g;

/** Remove control characters so a file or registry name cannot drive the terminal. */
export function clean(value) {
  // eslint-disable-next-line no-control-regex
  return String(value).replace(/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g, ' ');
}

/** Hide anything in a line that looks like a secret, then shorten it. */
export function redact(line, max = 100) {
  let out = clean(line).trim();
  const key = out.match(SECRET_KEY);
  if (key) {
    const rest = out.slice(key.index + key[0].length);
    const separator = rest.match(/^[\w-]*["']?\s*[:=\s]\s*/);
    out = out.slice(0, key.index + key[0].length) + (separator ? separator[0] : ' ') + '[hidden]';
  }
  out = out
    .replace(/(\w+:\/\/)[^\s/@]+@/g, '$1[hidden]@')
    .replace(KNOWN_TOKEN, '[hidden]')
    .replace(/[A-Za-z0-9_+=-]{24,}/g, (word) => (/\d/.test(word) && /[A-Za-z]/.test(word) ? '[hidden]' : word));
  return out.length > max ? out.slice(0, max - 3) + '...' : out;
}
