---
title: Versions of the project
category: studio
keys:
---
Studio keeps versions of the project file with Git: a list of saved versions, a comparison of what changed in ST, FBD and Ladder, and synchronization with a server. You do not need to know Git for the everyday work.

## Opening it

- File → Versions …, or Versions … under Project information.
- The card at the top says whether there are changes since the last version, which version is the last one and whether the project follows a server.
- If the project is not in a version history yet, Start a version history creates one in the project folder on this PC. Nothing is sent anywhere.

## Saving a version

- Save as version … asks what has changed. Save version keeps how the whole project looks now. If the editor has unsaved changes, the project is saved first.
- The first time, Studio asks for the name and email stored with each version.
- Compare with the last version shows the changes per ST source, FBD and Ladder network and setup section, before and after.

## The list of versions

- Now is the project as it is, the rows below are the saved versions, newest first.
- Point at a version: Compare with now shows what has changed since then, Open as copy opens that version as a new, unsaved project. The history is not changed, and the open project stays as it is until you choose.

## Synchronizing with a server

- Connect a server … opens the server settings under Advanced.
- Synchronize gets new versions from the server and sends yours. If only the server has new versions, the project is updated and opened again. Save your changes as a version first.
- If both you and the server have new versions, Studio does not merge them by itself; Compare with the server shows the difference.

## Advanced

- Advanced (Git) has branches, staging, the server connection, the author and the full history, with Git's own words.
- Studio only fast-forwards and never force-pushes.
- Project packages (File → Export project package …) are an alternative without Git.
- See also [[GETTING_STARTED]].
