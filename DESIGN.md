# Headroom interface language

Headroom is a music studio first. The interface is quiet and utilitarian so the rack, notes, automation, channel colours and meter movement remain the visual focus. New features must look like the existing native desktop application, not a separate web product.

## Source of truth

- `app/src/ui/theme.rs`: Bricolage type (400/600), the dark/light palettes, type styles, spacing, selected state, shadow and radii. The UI intentionally stays grey; the selected paper-white/dark state is not an AI accent. The twelve sound colours belong to channels, patterns, and tracks. Green and red indicate genuine operational success/error only.
- `app/src/ui/widgets.rs`: shared `button` (32 px high, 9 px radius), `small` (24 px icon action), `drop_button` (28 px), `item_on` (30 px menu row), `pick`, `toggle`, `title` (600 weight, 13 px), `note` (400 weight, 12 px), and `rule`. Use these before inventing controls. Keep icons from `icons.rs`; tooltips and actionable labels must describe the actual operation.
- `app/src/ui/dialogs.rs`: one modal surface, 20 px inset, 16 px radius, 1 px outline and shared shadow. Settings uses an 18 px 600-weight heading, 150 px left label column, 28 px rows, 8 px vertical spacing, thin section rules, native selectors, and short muted helper text. Confirmation uses the same right-aligned footer and a single primary action.
- Compare any settings addition against Sound, Look, Working, and Export. Optional tools follow the established sections, not ahead of the studio's core function.

## Settings and optional integrations

Use flat rows and section rules. A client or server selector is one standard control, not a branded array of coloured tiles; additional options can appear in the native menu row style within the available scroll area. Long paths wrap and remain selectable. Keep secondary technical data (configuration paths, copied snippets, raw protocol details) behind a clearly named disclosure until needed.

Do not use a marketing header, gradients, illustrations, numbered onboarding boxes, nested rounded cards, large decorative status badges, or redundant instructional paragraphs. Use a short title, straightforward labels, and one clear primary action. Status messages are plain text after a real operation, with the theme's semantic colour.

Permissions and changes are explicit: show the actual selected project scope, optional read-only library, target configuration file, and backup semantics before writing. A connection test must reflect an actual handshake; do not imply the AI client itself is connected if only its local companion was tested. Preview and copy remain available without applying. Inactive features must not run background helpers or consume resources.

## Visual acceptance before release

1. Open the actual built desktop app and compare the new screen with the original Settings/Export screen in the same run. Do not substitute mockups.
2. Exercise all new selectors, scrolling, modal/back/cancel paths, disabled states, scope selection, success and error handling; the footer and close button must remain reachable. Test ordinary and minimum 980×620 window dimensions, and supported UI scaling where practical.
3. Check English and Vietnamese, dark and light palettes, narrow labels, long Unicode paths, and empty/missing configurations. No control may overlap, clip, vanish behind a foreground layer, or be impossible to reach by scrolling. Use compact wrapping/elision for controls and show full paths where the user reviews access.
4. Verify keyboard and mouse actions against actual app behaviour, not appearance alone. Avoid adding background polling or loading expensive resources on every frame.
5. Capture real screenshots for review, distinguish not-yet-tested OS/hardware from verified behaviour, and keep regression tests running in the release workflow.

### Floating controls and modal stability
Dropdowns and popovers are anchored overlays, never additional in-flow rows. Opening, closing, cancelling or navigating them must not change the geometry of the parent panel, trigger, footer or unrelated controls. Flip above/below and cap scrolling to the available viewport; keep rows equal width, and let Escape/outside click dismiss only the topmost control. Settings-page transitions must preserve the existing modal shell and veil without a blank or flickering frame. Verify actual built-app geometry before/open/after and capture transition frames at normal and minimum window sizes, in English/Vietnamese and every supported theme.
