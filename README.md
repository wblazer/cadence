# Cadence Studio Sessions

[Start here](Cadence%20Sessions/Start%20here.md) for listening lessons, editable songs and tools. The [Desk guide](Cadence%20Sessions/Desk%20guide.md) covers the studio controls.

Clone the sessions beside the [studio source](https://github.com/wblazer/cadence/tree/main) so switching branches won’t remove the songs:

```sh
git clone --single-branch --branch studio-sessions git@github.com:wblazer/cadence.git cadence-sessions
```

Open `Cadence Sessions/Cadence by ear.html` locally in a browser, or drag a `.cadence` file into [Cadence Studio v0.2.0](https://github.com/wblazer/cadence/tree/v0.2.0) or newer. Keep the folder together and save edits under a new name.

To launch the matching studio on x86_64 NixOS with flakes enabled, run this from the parent directory:

```sh
git clone --branch v0.2.0 git@github.com:wblazer/cadence.git cadence
cd cadence
nix run .
```
