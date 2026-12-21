// Shared by the offline comparison player and the build-time byte check.
export async function unpack(clip) {
  const zipped = Uint8Array.from(atob(clip.data), c => c.charCodeAt(0));
  const stream = new Blob([zipped]).stream().pipeThrough(new DecompressionStream('deflate'));
  const data = new DataView(await new Response(stream).arrayBuffer());
  const span = 160 * 120;
  const pixels = new DataView(new ArrayBuffer(span * clip.count * 4));
  let cursor = 0, pixel = 0;
  while (cursor < data.byteLength) {
    const gap = data.getUint8(cursor++);
    if (gap === 255) {
      pixel = data.getUint32(cursor, true);
      cursor += 4;
    } else if (gap === 254) {
      pixel += data.getUint16(cursor, true);
      cursor += 2;
    } else {
      pixel += gap;
    }
    pixels.setUint32(pixel * 4, data.getUint32(cursor, true), true);
    cursor += 4;
  }
  // The same byte lanes combine correctly on either endianness.
  const words = new Uint32Array(pixels.buffer);
  for (let i = span; i < words.length; i++) words[i] ^= words[i - span];
  return new Uint8ClampedArray(pixels.buffer);
}
