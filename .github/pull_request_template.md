## Summary

<!-- What changed and why. -->

## Test results

<!--
Run these on the final commit. Tick what you ran and say why you skipped the rest.
-->

- [ ] `pnpm lint && pnpm typecheck && pnpm test:coverage`
- [ ] `pnpm build`
- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`

<details>
<summary>Output</summary>

```text
Paste the end of each command's output, with the pass and fail counts and the coverage summary.
```

</details>

## Playwright video

<!--
Required for any visible change. Otherwise write "No visible change".

Record the changed flow with Playwright against `pnpm dev`, which runs on sample mail:

  const context = await browser.newContext({ recordVideo: { dir: 'videos' } })
  // use context.newPage(), go to the dev server, walk through the flow
  await context.close() // writes the video

Drag the .webm or .mp4 into this box. Do not commit it.
Never record a real mailbox, address or API key.
-->
