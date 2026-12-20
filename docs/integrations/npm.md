# npm and bun

The local package lives in [`integrations/npm`](../../integrations/npm). Its name is `archmonitor`. The `bin` entry execs the native CLI. The package does not reimplement analysis.

v1 does not publish this package to the npm registry. Install the native binary first:

```bash
cargo build --release
export PATH="$PWD/target/release:$PATH"
```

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
2. `archmonitor` on `PATH`, skipping the npm wrapper itself
3. `./target/release/archmonitor`
4. `./target/debug/archmonitor`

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

The script still needs the native binary on `PATH` or `ARCHMONITOR_BIN`.
