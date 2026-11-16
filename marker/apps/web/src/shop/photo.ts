/** Photo bytes for the pattern reader (fixui11, round 1.1).
 * Many cheap phones save 50 megapixel photos. The engine reads up to 12 megapixels, so a bigger photo is scaled
 * down here first (the A4 sheet in the photo gives the real size, so scaling changes nothing). A file that is not a
 * picture gets a plain message instead of decoder text. */
export const MAX_PIXELS = 12_000_000;
export class NotAPhoto extends Error {
  constructor() { super('This file is not a photo.'); this.name = 'NotAPhoto'; }
}

/** Width and height from the picture header (the browser does not decode all pixels for this). */
function size(file: Blob): Promise<{ width: number; height: number }> {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(file), img = new Image();
    img.onload = () => { URL.revokeObjectURL(url); resolve({ width: img.naturalWidth, height: img.naturalHeight }); };
    img.onerror = () => { URL.revokeObjectURL(url); reject(new NotAPhoto()); };
    img.src = url;
  });
}

/** Scale factor so `width × height` fits in `max` pixels (1 when it already fits). */
export function fitScale(width: number, height: number, max = MAX_PIXELS): number {
  const pixels = width * height;
  return pixels > max ? Math.sqrt(max / pixels) * 0.995 : 1;
}

export async function photoBytes(file: File): Promise<{ bytes: Uint8Array; scaled: boolean }> {
  const { width, height } = await size(file);
  if (!width || !height) throw new NotAPhoto();
  const k = fitScale(width, height);
  if (k === 1) return { bytes: new Uint8Array(await file.arrayBuffer()), scaled: false };
  const w = Math.max(1, Math.floor(width * k)), h = Math.max(1, Math.floor(height * k));
  // Decode straight to the smaller size where the browser can (less memory on a phone).
  const bitmap = await createImageBitmap(file, { resizeWidth: w, resizeHeight: h, resizeQuality: 'high' }).catch(() => createImageBitmap(file));
  const canvas = document.createElement('canvas'); canvas.width = w; canvas.height = h;
  const g = canvas.getContext('2d');
  if (!g) throw new Error('This phone could not make the photo smaller. Take the photo at 12 megapixels or less.');
  g.imageSmoothingQuality = 'high';
  g.drawImage(bitmap, 0, 0, w, h); bitmap.close();
  const blob = await new Promise<Blob>((resolve, reject) => canvas.toBlob(b => b ? resolve(b) : reject(new Error('This phone could not make the photo smaller. Take the photo at 12 megapixels or less.')), 'image/jpeg', 0.92));
  canvas.width = canvas.height = 0;
  return { bytes: new Uint8Array(await blob.arrayBuffer()), scaled: true };
}
