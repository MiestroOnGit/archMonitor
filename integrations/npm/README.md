# archmonitor

Runs [archMonitor](https://github.com/MiestroOnGit/archMonitor), an architecture fitness checker, from npm or bun.

```bash
npm install --save-dev archmonitor
npx archmonitor init
npx archmonitor check
```

The install step downloads the release binary for your platform and checks it against the published SHA-256 sums. Set `ARCHMONITOR_SKIP_DOWNLOAD=1` to skip it, and `ARCHMONITOR_BIN` to use a binary of your own.
