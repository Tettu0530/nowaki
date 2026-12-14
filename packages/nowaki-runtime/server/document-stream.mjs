// The streamed documents: `streaming = "early"` (the shell before any loader runs) and
// `streaming = true` (the shell once the loaders have run, then the body).

import { renderToReadableStream } from "preact-render-to-string/stream";

export function earlyDocument(head, tail, { node, onError }) {
  const enc = new TextEncoder();
  return new ReadableStream({
    async start(controller) {
      controller.enqueue(enc.encode(head));
      try {
        const reader = (await renderToReadableStream(await node())).getReader();
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          controller.enqueue(typeof value === "string" ? enc.encode(value) : value);
        }
      } catch (err) {
        controller.enqueue(enc.encode(await onError(err)));
      }
      controller.enqueue(enc.encode(tail));
      controller.close();
    },
  });
}

export function streamedDocument(head, bodyStream, tail) {
  const enc = new TextEncoder();
  const reader = bodyStream.getReader();
  return new ReadableStream({
    async start(controller) {
      controller.enqueue(enc.encode(head));
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        controller.enqueue(typeof value === "string" ? enc.encode(value) : value);
      }
      controller.enqueue(enc.encode(tail));
      controller.close();
    },
  });
}
