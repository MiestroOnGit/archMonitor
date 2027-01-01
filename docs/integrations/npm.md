# npm and bun

Install [the local package](../../integrations/npm) from an archMonitor checkout. It runs the native CLI and is not yet on the npm registry.

## npx and bunx

Run either command from the checkout.

```bash
npx --yes --package ./integrations/npm archmonitor check
bunx --package ./integrations/npm archmonitor check
```

Or install the package first. Replace `./integrations/npm` with its path if you are in another project.

```bash
npm install --no-save ./integrations/npm
npx archmonitor check
```

```bash
bun add ./integrations/npm
bunx archmonitor check
```

The wrapper defaults to `check` and passes arguments through to the CLI.

```bash
npx archmonitor check --format json
npx archmonitor check --config archmonitor.yaml
```

## Binary lookup

The install script downloads the matching release and verifies it against `SHA256SUMS`. If the download fails, installation still succeeds. The wrapper looks for a binary in this order.

1. `ARCHMONITOR_BIN`
2. The downloaded binary
3. `archmonitor` on `PATH`, skipping the wrapper itself
4. `./target/release/archmonitor`
5. `./target/debug/archmonitor`

If it finds none, the wrapper tries the download on first use. Setting `ARCHMONITOR_BIN` or `ARCHMONITOR_SKIP_DOWNLOAD=1` disables both downloads.

```bash
ARCHMONITOR_BIN=/opt/archmonitor npx archmonitor check
```

- If bun or pnpm skipped the install script, use `bun pm trust archmonitor` or `pnpm approve-builds` to approve it.
- For a proxy, set `HTTPS_PROXY` and install `curl`.
- For a release mirror, set `ARCHMONITOR_RELEASES` to its URL.

## package.json script

```json
{
  "scripts": {
    "archmonitor": "archmonitor check"
  }
}
```

Run `npm run archmonitor` or `bun run archmonitor`.
