use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "class Service { constructor(a: string, private b?: number, c: boolean = f(), d: string[], e: Map<string, number> | null, f: 'on' | 'off', g: Readonly<Record<string, Date>>, h: { host: string; port?: number }, i = 3, j = -1, k = 'x', ...l: string[]) {} }",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "class Service { constructor(a: Repo, private readonly b: Handler[], c: () => string, d: any, e, f = null, @Inject(TOKEN) g: app.Clock, { h, i }: Deps, name: string) {} }",
        collaborators: 8,
    },
    Case {
        name: "@Inject() properties add to the constructor",
        source: "class Service { @Inject() a: Repo; @Inject(CLOCK) private readonly b: Clock; @inject(BUS) c!: Bus; @Inject(URL) url: string; @Input() d: Item; constructor(e: Log) {} }",
        collaborators: 4,
    },
    Case {
        name: "Angular inject() fields",
        source: "class Service { a = inject(Repo); private readonly b = inject<Clock>(CLOCK, { optional: true }); c$ = toSignal(inject(Bus).events()); url: string = inject(URL); later = () => inject(Log); d = this.injector.inject(Mail); e = new Repo(); }",
        collaborators: 3,
    },
    Case {
        name: "parameters that carry data",
        source: r#"
enum Mode { On }
type Level = 'low' | 'high';
interface Options { /** The host. */ readonly host: string; mode?: Mode; children: Options[] }
interface Clock { now(): Date }
interface Hooks { done: () => void }
interface Deps { repo: Repo }
interface MoreOptions extends Base { port: number }
class Service {
  @Inject() unused: Options;
  constructor(a: Mode, b: Level, private c: Options, d: Partial<Options>[], e: Clock, f: Hooks, g: Deps, h: MoreOptions, i: Repo) {}
}
"#,
        collaborators: 5,
    },
];
