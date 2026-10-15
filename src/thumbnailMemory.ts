/** Only compressed, small thumbnails live here, never decoded pixels or originals. */
class ThumbnailMemory {
  private entries = new Map<string, Blob>();
  private bytes = 0;
  constructor(private limit = 16 * 1024 * 1024, private maxEntries = 160) {}

  get(key: string) {
    const blob = this.entries.get(key);
    if (blob) { this.entries.delete(key); this.entries.set(key, blob); }
    return blob;
  }
  put(key: string, blob: Blob) {
    this.delete(key);
    if (blob.size > this.limit) return;
    this.entries.set(key, blob);
    this.bytes += blob.size;
    while (this.bytes > this.limit || this.entries.size > this.maxEntries) this.delete(this.entries.keys().next().value!);
  }
  delete(key: string) {
    const blob = this.entries.get(key);
    if (blob) this.bytes -= blob.size;
    this.entries.delete(key);
  }
  clear() { this.entries.clear(); this.bytes = 0; }
}
export { ThumbnailMemory };
export const thumbnailMemory = new ThumbnailMemory();
