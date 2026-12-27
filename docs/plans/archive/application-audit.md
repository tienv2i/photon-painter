# Application audit

## Wave 1
Run workspace CI and exercise document editing, persistence and recent shape changes in isolated sessions. Check canvas interaction paths against command behavior.

Done when findings include reproducible evidence, affected code, severity and verification limits.

## Completion at 478fcf7

Tested 34 isolated CLI batches and two desktop processes via the live control server. No application changes. Priorities below refer to open findings.

| Risk | Reproduction and outcome | Regression criterion |
| --- | --- | --- |
| Critical | Leave A dirty, edit B with an existing path, execute the Ctrl+W command without an ID and press Save. One prompt closes both documents. A tab-specific ID closes only B. | Freeze the target before processing the queue and close each ID once. |
| Critical | Open A.pcz, add a star, export B.pcz, Undo, edit background and Save. The original A.pcz changes. | History must preserve the current save destination. |
| Critical | Autosave document 1, restart without recovering, then create and close a blank document 1. The old recovery file disappears. | Cleanup can only remove a snapshot owned by the current document. |
| High | Save an added layer, Undo and close. The one-layer document closes silently while the file still contains two layers. | Compare current content against the latest saved revision. |
| High | Export a vector as ORA, close and press Save. The pending close ignores the lossy warning and drops editable vectors. | Require a lossless destination or explicit acceptance of lost editability. |
| High | Restart an isolated window. Recovery discovery misses the previous process directory. | Show snapshots from terminated instances while protecting active ones. |
| Medium | Autosave, close and save to an existing PCZ path. The saved document still appears in recovery. | Clear its own snapshot after success. |
| Medium | Request an invalid shape kind or edit corner 32 on a five-point star. The engine creates a rectangle or edits corner 9. | Reject invalid inputs before changing state. |
| Medium | Set star radii 14/5, then commit an inner radius. Responses report the rectangle default or outer radius. The declared star ratio range also exceeds the rendered range. | Align schemas, return values, controls and geometry. |

The desktop test invoked the same command as Ctrl+W through RPC and pressed the dialog button through the UI command. Physical keyboard, tablet, exhaustive theme and locale combinations and large canvases remain untested.
