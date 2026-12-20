import { BaseStore, Store } from "../contracts/store";
import { log } from "$lib/log";

export class MemoryStore extends BaseStore implements Store {
  constructor(private prefix: string) {
    super();
  }

  get(id: string): string {
    log(id);
    return `${this.prefix}:${id}`;
  }
}
