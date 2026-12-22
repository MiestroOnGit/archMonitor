use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "interface -> abstract -> concrete",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface P { x(): void }
export abstract class B implements P { abstract x(): void }
export class C extends B { x() {} }
",
        )],
        reported: &[],
    },
    Case {
        name: "interface extends interface -> class",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface P { x(): void }
export interface Q extends P { y(): void }
export class C implements Q { x() {} y() {} }
",
        )],
        reported: &[],
    },
    Case {
        name: "declaration merging, same file",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface P { x(): void }
export interface P { y(): void }
export class C implements P { x() {} y() {} }
",
        )],
        reported: &[],
    },
    Case {
        name: "declare global / module augmentation",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export {};
declare global { interface Window { app: string } }
declare module 'express' { interface Request { user: string } }
",
        )],
        reported: &[],
    },
    Case {
        name: "ambient .d.ts interface",
        min: 1,
        files: &[(
            "src/a/env.d.ts",
            r"interface ImportMetaEnv { readonly VITE_URL: string }
",
        )],
        reported: &[],
    },
    Case {
        name: "data-shape interface (props)",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface User { id: string; name?: string }
export const u: User = { id: '1' };
",
        )],
        reported: &[],
    },
    Case {
        name: "callable / constructable interface",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface Fn { (x: number): string }
export interface Ctor { new (): Date }
",
        )],
        reported: &[],
    },
    Case {
        name: "object literal typed as interface",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface Store { get(k: string): string }
export const s: Store = { get: (k) => k };
",
        )],
        reported: &[],
    },
    Case {
        name: "ordinary lonely interface with methods",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface Port { save(x: string): void }
",
        )],
        reported: &["Port"],
    },
    Case {
        name: "mixin base",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export abstract class Base { abstract x(): void }
const M = (B: any) => B;
export class C extends M(Base) { x() {} }
",
        )],
        reported: &[],
    },
    Case {
        name: "class and interface merge",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface Foo { x(): void }
export class Foo { y() {} }
",
        )],
        reported: &[],
    },
    Case {
        name: "factory returns literal",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface A { x(): void }
export interface B { x(): void }
export interface C { x(): void }
export function make(): A { if (1) { return { x() {} }; } return { x() {} }; }
export const mk = (): B => ({ x() {} });
export const c = { x() {} } satisfies C;
",
        )],
        reported: &[],
    },
    Case {
        name: "callback in factory is not its return",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface A { x(): void }
export function make(xs: any[]): A { xs.map(() => { return { x: 1 }; }); return build(); }
declare function build(): any;
",
        )],
        reported: &["A"],
    },
    Case {
        name: "unchecked cast",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface A { x(): void }
export const a = {} as A;
",
        )],
        reported: &["A"],
    },
    Case {
        name: "empty interface extends contract",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface A { x(): void }
export interface B extends A {}
export interface D { id: string }
export interface E extends D { n: number }
",
        )],
        reported: &["A", "B"],
    },
    Case {
        name: "merge across method and data",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"export interface A { id: string }
export interface A { x(): void }
",
        )],
        reported: &["A"],
    },
    Case {
        name: "imported through a barrel",
        min: 1,
        files: &[
            (
                "src/a/c/a.ts",
                r"export interface A { x(): void }
",
            ),
            (
                "src/a/c/index.ts",
                r"export * from './a';
",
            ),
            (
                "src/a/b.ts",
                r"import { A } from './c';
export class I implements A { x() {} }
",
            ),
        ],
        reported: &[],
    },
    Case {
        name: "ambient class and abstract class",
        min: 1,
        files: &[(
            "src/a/a.ts",
            r"declare abstract class A { abstract x(): void }
export abstract class B { abstract x(): void }
",
        )],
        reported: &["B"],
    },
];
