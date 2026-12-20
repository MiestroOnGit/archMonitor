export interface Store {
  get(id: string): string;
}

export abstract class BaseStore implements Store {
  abstract get(id: string): string;
}
