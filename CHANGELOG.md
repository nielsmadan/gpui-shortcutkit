# Changelog

`curtains` writes each release's section from its commit messages when the release is cut.
Don't edit this file by hand or add an `Unreleased` section; `curtains` refuses to release while
one is present.

## 0.2.0 - 2026-12-29

### Features

- Add keyboard and screen reader accessibility to palette, legend, and recorder (#5)
- Add keyboard and screen reader accessibility to shortcut preferences (#6)

## 0.1.1 - 2026-12-27

### Fixes

- Use high-contrast command palette highlight color
- Wrap overflowing context picker tabs in settings
- Prevent canvas header clipping in example app

## 0.1.0 - 2026-12-22

### Features

- Add workspace scaffold and shortcutkit-core engine
- Add gpui-shortcutkit integration, global hotkeys, UI and command palette
- Add multi-window shortcutkit-example app
- Publish to crates.io with a release workflow
