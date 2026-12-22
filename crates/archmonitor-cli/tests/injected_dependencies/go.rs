use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "package a\n\ntype Service struct{}\n\nfunc NewService(ctx context.Context, a string, b, c int, d []string, e time.Duration) *Service { return nil }\n",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "package a\n\ntype Service struct{}\n\nfunc NewService(a *Repo, b, c Clock, d string) *Service { return nil }\n",
        collaborators: 3,
    },
    Case {
        name: "parameters that carry data",
        source: r#"package a

type Level int

type Broker struct{}

type Service struct{}

func NewService(a Level, b *Broker) *Service { return nil }
"#,
        collaborators: 1,
    },
];
