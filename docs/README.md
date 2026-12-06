# Koebi documentation

## Reading the documentation

The documentation is plain Markdown, next to the code it describes. There is nothing to build
or serve.

- **On GitHub**: browse [`docs/`](https://github.com/Kolosta/Koebi/tree/develop/docs). GitHub
  renders the Markdown and the Mermaid diagrams.
- **In VS Code**: open a `.md` file and press `Ctrl+Shift+V` (preview) or `Ctrl+K V` (preview
  beside the source). Diagrams need the "Markdown Preview Mermaid Support" extension
  (`bierner.markdown-mermaid`).
- **API reference**: generated from the doc comments of every crate:

  ```sh
  cargo doc --workspace --no-deps --open
  ```

  The pages land in `target/doc/` and open in the browser. CI builds them with
  `-D warnings`, so broken links or missing docs fail the build.

Start with the [architecture overview](architecture/overview.md), then the guide for the area
you work on.

## Architecture

- [Overview](architecture/overview.md): layers, crates, frame lifecycle, ownership.
- [The document, its canvas and the editors](architecture/document-and-canvas.md): the document
  graph, its rendering, editing across editors, files and modules, and the roadmap in phases.
- [Rectangles and the pixel grid](architecture/pixel-grid.md): why straight edges snap to pixels
  and curves stay smooth.
- [Windows](architecture/windows.md): the application bar, several windows and the settings.
- [GPU abstraction](architecture/gpu-abstraction.md): the Vulkan RHI, and why it differs from
  Blender's GPU module.
- [Architecture decision records](adr/README.md): the reasons behind every structural choice.

## Design system

- [Design system](design-system/README.md): tokens, tiers, themes, overrides, views, color
  vision, and how to define and read tokens.
- [Color](design-system/color.md): palettes ordered by contrast, the step for each use, the
  themes, and the contrast every theme guarantees.
- [Components](design-system/components.md): how `koebi-ui` components read their tokens,
  and how to write one.
- [Gallery](design-system/gallery.md): what the application's window shows, where the design
  state is saved, and the design options of the command line.
- [Porting report](design-system/porting.md): the differences between Koebi's tokens and the
  token table of the previous application.

## Development

- [Setup](development/setup.md): toolchains per OS (Rust, Vulkan SDK, CMake, Android, Xcode).
- [Gitflow](development/gitflow.md): branches, commits, pull requests, releases.
- [Coding standards](development/coding-standards.md): Rust style, unsafe, errors, performance.
- [Testing](development/testing.md): test levels, GPU tests, golden images.
- [Actions and shortcuts](development/actions-and-shortcuts.md): declaring actions, when they
  run, modal conventions, input settings.
- [Editors](development/editors.md): kinds and their state, templates, their shortcuts.
- [Feature parity with Carto](development/feature-parity.md): every feature of the previous C++
  application, the phase that brings it back, and its defects not to repeat.
- [Icons](development/icons.md): the SVG subset icons are drawn in, adding one, color zones.
- [The `.koebi` file](development/koebi-file.md): the container, its sections and records, how
  damaged, older and newer files are read.
- [Translation](development/translation.md): catalogs, tools and workflow for translators, marking
  messages, adding a language.
- [CI/CD](development/ci-cd.md): workflows, required checks, releases, artifacts.
- [Platforms](development/platforms.md): building and running on each platform.
- [GitHub setup](development/github-setup.md): branch protection, labels, security features.

## AI-assisted development

- [Working with Claude Code](ai/claude-code.md): the configuration in this repository, the
  available options (plugins, skills, agents, hooks, MCP, GitHub Actions) and token hygiene.
