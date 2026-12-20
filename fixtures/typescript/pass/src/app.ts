import { MemoryStore } from "./impl/memory_store";
import { Store } from "./contracts/store";

export function start(store: Store = new MemoryStore("mem")): string {
  return store.get("1");
}
