// API and file routes (`routes/api/x.ts`, `feed.xml.ts`): the method export that answers, and
// what its return value becomes. Also the results middleware, actions and handlers return.

const JSON_CT = { "content-type": "application/json; charset=utf-8" };

export async function handleApi(mod, ctx, fileExt) {
  const fn = pickMethodHandler(mod, ctx.method);
  if (!fn) {
    return { status: 405, headers: JSON_CT, body: JSON.stringify({ error: "Method Not Allowed" }) };
  }
  const out = await fn(ctx);
  const res = toResult(out);
  if (res) return res;
  // File routes (feed.xml.ts, og/[card].png.ts): a string or bytes is the file itself, typed by
  // the route's extension. Objects are still JSON.
  if (fileExt && (typeof out === "string" || out instanceof Uint8Array || out instanceof ArrayBuffer)) {
    return {
      status: 200,
      headers: { "content-type": contentTypeForExt(fileExt) },
      body: out instanceof ArrayBuffer ? new Uint8Array(out) : out,
    };
  }
  // A plain `{ status, headers, body }` object: a string body is sent as-is, anything else as JSON.
  if (out && typeof out === "object" && ("body" in out || "status" in out)) {
    return {
      status: out.status ?? 200,
      headers: { ...JSON_CT, ...(out.headers ?? {}) },
      body: typeof out.body === "string" ? out.body : JSON.stringify(out.body ?? null),
    };
  }
  return { status: 200, headers: JSON_CT, body: JSON.stringify(out ?? null) };
}

// Kept in step with nowaki-core `public::content_type` (the same types a file in public/ gets).
const EXT_TYPES = {
  html: "text/html; charset=utf-8", htm: "text/html; charset=utf-8", css: "text/css; charset=utf-8",
  js: "text/javascript; charset=utf-8", mjs: "text/javascript; charset=utf-8", json: "application/json",
  map: "application/json", webmanifest: "application/manifest+json", txt: "text/plain; charset=utf-8",
  xml: "application/xml", rss: "application/rss+xml", atom: "application/atom+xml", csv: "text/csv; charset=utf-8",
  md: "text/markdown; charset=utf-8", svg: "image/svg+xml", png: "image/png", jpg: "image/jpeg",
  jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", avif: "image/avif", ico: "image/x-icon",
  pdf: "application/pdf", wasm: "application/wasm", ics: "text/calendar; charset=utf-8",
};
function contentTypeForExt(ext) {
  return EXT_TYPES[ext.slice(1).toLowerCase()] ?? "application/octet-stream";
}

// The request's method export (`GET`, `POST`, ...), else the default export. Lowercase method
// exports (`export function get`) were an undocumented alias, removed in 0.20.0: a module with one
// fails every request with an error naming the export, instead of answering 405 or falling
// through to `default`. Checked once per module.
const API_METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const checkedApiModules = new WeakSet();
function pickMethodHandler(mod, method) {
  if (!checkedApiModules.has(mod)) {
    const lower = API_METHODS.find((m) => typeof mod[m.toLowerCase()] === "function");
    if (lower) {
      throw new Error(`API route exports \`${lower.toLowerCase()}\`: method exports are uppercase (\`${lower}\`). The lowercase alias was removed in 0.20.0.`);
    }
    checkedApiModules.add(mod);
  }
  const named = mod[method];
  if (typeof named === "function") return named;
  if (typeof mod.default === "function") return mod.default;
  return null;
}

// Returning null means the value is treated as data.
export function toResult(out) {
  if (out == null) return null;
  if (typeof Response !== "undefined" && out instanceof Response) {
    return responseToResult(out);
  }
  if (out && out.__nowakiResult) return out; // ctx.redirect() / json() / html() / text()
  return null;
}

function responseToResult(res) {
  const headers = {};
  for (const [k, v] of res.headers) headers[k] = v;
  return { status: res.status, headers, stream: res.body, body: undefined, _response: res };
}
