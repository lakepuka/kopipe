// webp.mjs — 連続スクリーンショットをアニメーション WebP にまとめる。
//
// 1 コマごとの圧縮はブラウザの canvas に任せ、ここではコンテナ（RIFF）だけを組み立てる。
// ffmpeg などを入れなくても撮り直せるようにするため。

const u24 = (n) => Buffer.from([n & 255, (n >> 8) & 255, (n >> 16) & 255]);

function chunk(id, body) {
  const head = Buffer.alloc(8);
  head.write(id, 0, "latin1");
  head.writeUInt32LE(body.length, 4);
  return Buffer.concat([head, body, Buffer.alloc(body.length % 2)]); // 奇数長は 1 バイト詰める
}

// 静止画の WebP から、画素の入ったチャンクだけを取り出す。
function pixelChunks(webp) {
  const found = [];
  for (let at = 12; at < webp.length; ) {
    const id = webp.toString("latin1", at, at + 4);
    const size = webp.readUInt32LE(at + 4);
    if (["VP8 ", "VP8L", "ALPH"].includes(id)) {
      found.push(chunk(id, webp.subarray(at + 8, at + 8 + size)));
    }
    at += 8 + size + (size % 2);
  }
  return Buffer.concat(found);
}

function mux(frames, width, height) {
  const header = Buffer.concat([Buffer.from([0x02, 0, 0, 0]), u24(width - 1), u24(height - 1)]);
  const loop = Buffer.alloc(6); // 背景色 0・無限ループ
  const body = frames.map(({ x, y, w, h, ms, webp }) =>
    chunk(
      "ANMF",
      Buffer.concat([
        ...[x / 2, y / 2, w - 1, h - 1, ms].map(u24),
        Buffer.from([0x02]), // 重ねずに置き換え、次のコマまで残す
        pixelChunks(webp),
      ]),
    ),
  );
  const content = [Buffer.from("WEBP"), chunk("VP8X", header), chunk("ANIM", loop), ...body];
  return chunk("RIFF", Buffer.concat(content));
}

// ページ内で実行する。前のコマから変わった範囲だけを切り出して可逆圧縮する。
async function encodeDiff(png) {
  const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${png}`)).blob());
  const { width, height } = image;
  const canvas = new OffscreenCanvas(width, height);
  const context = canvas.getContext("2d", { willReadFrequently: true });
  context.drawImage(image, 0, 0);
  const pixels = new Uint32Array(context.getImageData(0, 0, width, height).data.buffer);
  const before = globalThis.lastPixels;
  let [left, top, right, bottom] = before ? [width, height, -1, -1] : [0, 0, width - 1, height - 1];
  if (before) {
    for (let i = 0; i < pixels.length; i++) {
      if (pixels[i] === before[i]) continue;
      const x = i % width;
      const y = (i - x) / width;
      if (x < left) left = x;
      if (x > right) right = x;
      if (y < top) top = y;
      if (y > bottom) bottom = y;
    }
    if (right < 0) return null; // 変化なし
  }
  globalThis.lastPixels = pixels;
  // WebP のコマの位置は偶数しか指定できない。
  left -= left % 2;
  top -= top % 2;
  const part = new OffscreenCanvas(right - left + 1, bottom - top + 1);
  part.getContext("2d").drawImage(image, -left, -top);
  const blob = await part.convertToBlob({ type: "image/webp", quality: 1 }); // 1 で可逆になる
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  for (let i = 0; i < bytes.length; i += 8192) {
    binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
  }
  return { x: left, y: top, w: part.width, h: part.height, webp: btoa(binary) };
}

export async function createRecorder(send, tab, [width, height], scale) {
  // 撮影中のページに影響しないよう、圧縮は別のタブで行う。
  const { targetId } = await send("Target.createTarget", { url: "about:blank", newWindow: true });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const frames = [];

  return {
    // いまの画面を 1 コマとして撮り、ms だけ見せる。
    async shot(ms) {
      const { data } = await tab("Page.captureScreenshot", { format: "png" });
      const { result, exceptionDetails } = await send(
        "Runtime.evaluate",
        { expression: `(${encodeDiff})("${data}")`, awaitPromise: true, returnByValue: true },
        sessionId,
      );
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description);
      if (result.value) {
        frames.push({ ...result.value, ms, webp: Buffer.from(result.value.webp, "base64") });
      } else {
        frames.at(-1).ms += ms;
      }
    },
    async finish() {
      await send("Target.closeTarget", { targetId });
      return mux(frames, width * scale, height * scale);
    },
  };
}
