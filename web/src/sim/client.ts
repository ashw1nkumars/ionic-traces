import type { FromWorker, ReadyMessage, SnapshotMessage, ToWorker } from './protocol';

export interface ClientEvents {
  onReady(msg: ReadyMessage): void;
  onSnapshot(msg: SnapshotMessage): void;
  onAnalysis(id: number, tables: string[]): void;
  onError(message: string, fatal: boolean): void;
}

/** The page's end of the worker protocol. */
export class SimClient {
  private readonly worker: Worker;

  constructor(private readonly events: ClientEvents) {
    this.worker = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
    this.worker.addEventListener('message', (e: MessageEvent<FromWorker>) => {
      const m = e.data;
      switch (m.type) {
        case 'ready':
          this.events.onReady(m);
          break;
        case 'snapshot':
          this.events.onSnapshot(m);
          break;
        case 'analysis':
          this.events.onAnalysis(m.id, m.tables);
          break;
        case 'error':
          this.events.onError(m.message, m.fatal);
          break;
      }
    });
    this.worker.addEventListener('error', (e) => this.events.onError(e.message || 'worker failed', true));
  }

  send(msg: ToWorker): void {
    this.worker.postMessage(msg);
  }

  dispose(): void {
    this.worker.terminate();
  }
}
