use super::Case;

pub(crate) const CASES: &[Case] = &[
    Case {
        name: "plain constructor parameters",
        source: "class Service { public: Service(const std::string& a, unsigned int b, const char* c, bool d = true, std::vector<std::string> e, std::optional<std::uint32_t> f, std::chrono::milliseconds g, int h[], double) {} };",
        collaborators: 0,
    },
    Case {
        name: "constructor collaborators",
        source: "class Service { public: Service(Repo* a, const app::Clock& b, std::unique_ptr<Bus> c, std::vector<Handler*> d, std::function<int(int)> e, int (*f)(int), void* g, int h) {} };",
        collaborators: 7,
    },
];
