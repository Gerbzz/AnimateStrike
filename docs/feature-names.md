# Feature naming

Own-feature messages describe which symbol types support filters and blending without the comparative phrase “as in Animate”. Matching comments and explanatory prose use the same direct descriptions.

File-format interoperability references and required trademark/non-affiliation notices remain intact. Regression tests prevent the retired comparative phrase from returning to production display strings. No version, release workflow, release-stage setting or release hold is changed.

## Shape properties, lines to fills (2026-11-21)

Issue #530 asks for a properties button that turns a selected stroke into a fill. The reference app labels that button "Expand to Fill". That name is not used here. It is another product's name for this action, it is not in the shared names list, and it was not cleared: no register search is treated as a finding that the name is free (unclear means no). The button uses the label this command already has, **Convert Lines to Fills** (`modify.lines_to_fills`, Modify › Shape).

## Frame Picker and Layer effects (2026-11-28)

The panel that chooses a graphic instance's first frame is labelled "Frame Picker" (ADR 0141), the name the backlog (P-026) and issues #452 and #656 use. It is two ordinary words for what the panel does, in the pattern of "colour picker" and "date picker"; the reference app uses the same words for its panel. The checks of naming rule 4 (the owner's trademark list, the registers, three unrelated products using the words descriptively) were **not run** for this change: the session that built it had no web access. Until they are, treat the label as provisional; the panel id (`frame_picker`), its action and the commands do not depend on it, so a rename changes one label.

The Properties section for a layer's colour effect, blend mode and filters is labelled "Layer effects": ordinary words that several unrelated products use for effects applied to a layer. The same note applies: the register searches were not run.
