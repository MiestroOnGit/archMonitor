# npm and bun

The local package lives in [`integrations/npm`](../../integrations/npm). Its name is `archmonitor`. The `bin` entry execs the native CLI. The package does not reimplement analysis.

The install step of the package downloads the release binary of the same version and checks it against `SHA256SUMS`. Set `ARCHMONITOR_SKIP_DOWNLOAD=1` to skip the download. If the download fails, the install still succeeds and the wrapper looks for another binary.

bun and pnpm do not run install steps of packages that you have not approved. The wrapper then downloads the binary on its first run. To download it with the install instead, run `bun pm trust archmonitor` or `pnpm approve-builds`.

Behind a proxy, set `HTTPS_PROXY` as usual. The download then goes through `curl`, which has to be installed.

To download from a mirror of the GitHub releases, set `ARCHMONITOR_RELEASES` to its address. The install script reads the same variable.

The package is not on the npm registry yet. Install it from a checkout.

## npx and bunx

From a checkout of this repository:

```bash
npx --yes --package ./integrations/npm archmonitor check
bunx --package ./integrations/npm archmonitor check
```

After installing the local package:

```bash
npm install --no-save ./integrations/npm
npx archmonitor check
bun add ./integrations/npm
bunx archmonitor check
```

`npx archmonitor check` and `bunx archmonitor check` both run the native `archmonitor check` command. Extra CLI flags pass through:

```bash
npx archmonitor check --format json
npx archmonitor check --config archmonitor.yaml
```

If the wrapper is invoked with no arguments, it runs `check`.

## Binary lookup

The wrapper resolves the native binary in this order:

1. `ARCHMONITOR_BIN`
2. the binary downloaded by the install step
3. `archmonitor` on `PATH`, skipping the npm wrapper itself
4. `./target/release/archmonitor`
5. `./target/debug/archmonitor`

```bash
ARCHMONITOR_BIN=/opt/archmonitor npx archmonitor check
```

## package.json script

```json
{
  "scripts": {
    "archmonitor": "archmonitor check"
  }
}
```

```bash
npm run archmonitor
bun run archmonitor
```

Without the downloaded binary, the script needs one on `PATH` or in `ARCHMONITOR_BIN`.
