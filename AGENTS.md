# Super Windows project rules

Read [.cursor/rules/rules.mdc](.cursor/rules/rules.mdc) and follow its task-to-rule map before editing. Apply the relevant general guidance from the owner's [agent rules](https://github.com/mostafa-hashem/agents-rules) to this native Rust application.

- Keep Windows interop, inventory, cleanup policy, localization, and the UI separate. Explain safety assumptions at FFI and filesystem boundaries.
- Keep interface text in `src/strings.rs` and developer text, comments, and commits in English. Use native controls and system typography for keyboard navigation and accessibility.
- Follow the Super Mac–inspired obsidian-glass design system and GDI+ animation rules in `.cursor/rules/super-windows-mandatory-design.mdc`. Honor Windows High-Contrast mode and `SPI_GETCLIENTAREAANIMATION`.
- Confirm the vendor uninstall and leftover cleanup separately. Keep destructive operations off the UI thread, prevent duplicate actions, and report outcomes after verification.
- Keep leftover candidates opt-in. Respect other installed products, reparse points, shared locations, and Windows-managed data. Report unavailable actions and failed items.
- Run Cargo formatting, Clippy, tests, and a Windows release build. Exercise destructive integration paths with disposable fixtures only.
