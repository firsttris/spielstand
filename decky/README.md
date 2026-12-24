# Spielstand for Decky Loader

Spielstand in the Steam Deck's gaming mode: what waits for its upload, open conflicts with a choice,
and _Sync now_. It drives the [Spielstand agent](https://firsttris.github.io/spielstand/agent.html) on
the Deck, which has to be installed and paired first.

How to install and use it: <https://firsttris.github.io/spielstand/gaming-mode.html>

## Development

```bash
bun install
bun run lint && bun run typecheck && bun run test
./pack.sh   # spielstand-decky.zip
```

`main.py` runs the agent's command line and holds no rules of its own; `src/text.ts` turns its answers
into words; `src/index.tsx` is the page.
