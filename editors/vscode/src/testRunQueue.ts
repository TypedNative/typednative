/** Serial execution with one pending rerun while source changes accumulate. */
export class TestRunQueue {
  private running: Promise<void> | undefined;
  private pending = false;
  private stopped = false;
  constructor(private readonly run: () => Promise<void>) {}
  request(): Promise<void> {
    if (this.stopped) return Promise.resolve();
    this.pending = true;
    if (!this.running) this.running = this.drain().finally(() => { this.running = undefined; });
    return this.running;
  }
  stop(): void { this.stopped = true; this.pending = false; }

  private async drain(): Promise<void> {
    while (this.pending && !this.stopped) {
      this.pending = false;
      await this.run();
    }
  }
}
