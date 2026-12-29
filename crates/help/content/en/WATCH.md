---
title: Watch and force
category: studio
keys:
---
Watch shows the values of the program's variables while it runs on the controller. Force overrides a value for testing, for example to simulate an input.

## Reading values

- Build and upload the program first, so Studio knows its variables.
- Read live values (read only) updates the values continuously; Read once takes one snapshot.
- Watch shows the variables you have chosen, and starts empty. Search in the field at the top by name or type, and choose with Enter or a click. Choose variables… opens a window for adding many at once.
- In a program (ST, FBD, Ladder, SFC) or a variable list: right-click a variable and choose Add to Watch or Add to scope.
- List → Add the open program's variables takes the whole program. × in the row takes the variable out again. The list is saved with the project.
- The curve in the row shows the latest readings. Drag the variable to the scope to record it in every cycle; the label that follows the pointer says whether it can be dropped there.
- Changed values are highlighted. Hover over a value to see the previous one.
- The online values of an open program are read first, without changing the Watch list. When the program has more variables than the runtime reads at a time, the list gets the room that is left.

## Force

- Tick Allow force for this connection. The switch is off again after a new connection or upload.
- Right-click a value and choose Force value …, enter the new value and confirm.
- A forced variable keeps its value until it is released, also when Studio disconnects. Release frees one variable, Release all frees them all.
- Connecting, disconnecting or uploading while values are forced first gives a warning; doing it again goes ahead. A new program in Procerion Runtime starts without forces.
- Every force and release is logged with time, user and value.
- STRING variables (Procerion Runtime v0.9 and later) are shown as text and can be written and forced: type the text as it is, or as an IEC literal in single quotes ('It$'s', $N for a new line). At most 126 bytes.

## Recipes

Add object → Recipe Manager … under a PLC gives a recipe definition: rows are variables, columns are recipes (sets of values).

- Add variables … chooses from the last build; a value is checked against the variable's type as you type it.
- Write in a recipe's column sets the PLC's variables to its values once, after a confirmation. It is a plain write, not a force: the program may change them again. An empty value is left as it is. At most 64 values are taken between two scans, then the next 64.
- Read takes the PLC's values into the recipe; Read from the PLC as a new recipe makes a new column.
- Export CSV… and Import CSV… go to and from a spreadsheet (semicolon, the first row Variable;Type;Comment;recipes).
- Every value written is logged with time, user and value, as a force is.

### Recipes on the PLC

With **On the PLC** the recipes go with the program to the PLC (Procerion runtime v0.60.0 or newer), and the program loads and saves them itself, also without Studio. At the build, Studio declares four INT variables in the chosen program (the first the task calls unless another is chosen), for a definition named Beer:

- `Recipe_Beer_Load`: set it to a recipe's number (1, 2, … in the order of the columns) and the runtime writes the recipe's values between two scans.
- `Recipe_Beer_Save`: set it to a recipe's number and the runtime keeps the program's values of the variables in that recipe, in a file on the PLC that a restart or an upload keeps.
- `Recipe_Beer_Loaded`: the recipe loaded last.
- `Recipe_Beer_Status`: 1 loaded, 2 saved, −1 no such recipe, −2 not written, −3 not saved.

The runtime sets Load and Save back to 0 when it is done, so set them once (on an edge), not in every scan. A value the program saved is loaded until the project gives that value another one: the last change wins. **Fetch from the PLC** takes the values the PLC loads now into the recipes in Studio.

In an HMI, choose the definition under **Recipes** in a parameter list (Visu Designer → Parameters). Studio puts rows first in the list and keeps them in step: **Load recipe** and **Save into recipe**, where the operator picks a recipe by name, and the recipe loaded and the status. Saving overwrites the recipe on the PLC at once. With the HMI gateway on the PLC, writing must be on.

## Notes

- Force overrides the program and the inputs. Use it only on a system where that is safe.
- Not every runtime supports force; Studio shows what the connected one can do.
- See also [[GETTING_STARTED]].
