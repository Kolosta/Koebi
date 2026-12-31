# 0044. Components act on press, unless the press may start a drag

- Status: Accepted
- Date: 2026-12-31
- Deciders: @Kolosta

## Context

Buttons, dropdowns and menu items acted when the pointer was released over them after pressing
them, which let a press be cancelled by moving away. It also made every action wait for the end
of the click, about a tenth of a second, in an application whose frames take two milliseconds.
#483 asks that the interface answer at once.

Acting on press has three consequences that a release hid:

- **A text being edited** ends its edit at the press outside it. A release came frames later;
  a press comes in the same frame, and the component pressed may be drawn before the field: it
  would act on the value from before the typing.
- **The button is still down when the action is done.** What closes a menu or a dialog uncovers
  other components, which that same press must not hover or drag.
- **A menu opens under a press**, whose release then belongs to it.

## Decision

**A component acts in the frame of the press. It acts on the release when a press on it may
start a drag, and the design system's page lists those with their reasons.**

- `Activation::Press` is the default of buttons. The components that report `clicked` set it on
  the press; `Ui::interact`, the building block, keeps telling `pressed` from `clicked`, since a
  drag source needs both.
- **A press that ends a text field's edit reaches its component in the next frame**, once what
  was typed is applied, whatever the order they are drawn in. The interface asks for that frame
  itself.
- **A press whose component is gone stays spent until its release**: nothing is hovered or
  pressed, and no shortcut applies.
- **The press that opened a menu may choose in it**: held down and moved to an item, it lights
  it, opens submenus by resting, and its release chooses. A release that has not moved past the
  drag threshold leaves the menu open, so that a plain click opens it.

## Consequences

- A press can no longer be taken back by moving away. Actions are undone instead, and those that
  lose something ask first, as before.
- Whoever adds a component decides by one question: can a press on it start a drag?
- A widget of the application built on `Ui::interact` reads `pressed` to act; reading `clicked`
  is the exception, and says why.

## Alternatives considered

- **Keeping the release**, the usual convention of desktop systems: rejected by the maintainer
  for the delay it adds to every action.
- **A setting for either**: two behaviours to test in every component, for a difference that the
  exceptions already blur.
- **Asking every caller to end a text's edit before acting**: each would have to know the fields
  around it, and forgetting it loses what was typed without a word.
