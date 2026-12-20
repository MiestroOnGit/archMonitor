import { MemoryStore } from "./store";

export function start() {
  return new MemoryStore("mem").get("1");
}
