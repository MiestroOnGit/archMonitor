import { log } from "$lib/log";

export class MemoryStore {
  constructor(prefix) {
    this.prefix = prefix;
  }

  get(id) {
    log(id);
    return `${this.prefix}:${id}`;
  }
}
