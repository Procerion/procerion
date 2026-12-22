---
title: Templates
category: studio
keys:
---
A template is a starting point on the start page: a whole project to begin from, or a guided start that adds a controller, Main and blocks. Templates are files, not part of Studio: you can make your own, send them to others and install theirs.

## Start from a template

- On the start page, choose a template and Create project. A complete project (for example Home brewery) opens as a new, unsaved project: Save As gives it a name and place.
- The start window shows every template at once. The featured ones change by themselves at the top (the arrows move between them); the list to the left shows your favorites, your own templates or one category, and the search finds a template by name, description or what it holds. The star on a card marks it as a favorite. Closing the window without a project gives an empty project.

## Take parts of a template into your project

**File → Import from template …** brings parts of a template into the open project, onto the controller selected in the project tree. Choose the template on the left and tick what to take: the main program, programs and blocks, libraries, data sources, extension setups (such as OCPP), alarms, recipes, traces and HMI visualizations.

- The template's main program becomes a program of its own (named after the template; you can change the name), called by the template's task. A task the project lacks is added.
- A name the project has already gets a new one, which you can change. A part that is in the project as it is, is left out.
- When an instance gets a new name, the paths of the imported HMI pages, traces, recipes and data sources follow it (for example `MainInstance.Mode` → `EVChargingInstance.Mode`).
- Libraries come from the library catalogue with the libraries they need. A library the project has in another version is not changed: change it in the library catalogue first.
- The alarms of a controller run in one program, and so do its data sources. When the project has alarms in another program than the template's, the template's alarms cannot be ticked.

## Make a template of your project

- File → Save as template … asks for a name, a description, a category, highlights (one line each) and a PNG picture for the card.
- The template is saved in your template folder (Documents/Procerion/Templates, or the folder in `PROCERION_TEMPLATES`). My template folder on the start page opens it.
- Connections (address, user and certificate) never come along, and passwords are never in a project. The project information about the customer and the plant (customer, site, contact, notes, documents) comes along only when you tick it.

## Send a template to someone

- Choose the template on the start page and Export template …: it becomes one file, `Name.procerion-template`.
- The receiver chooses Install template … on the start page. Studio shows what the file holds before it is installed; nothing in it runs. A template they already have is replaced only when they confirm it.
- Every file in the package is checked against its SHA-256, and files outside the template folder are refused.
- The programs in a template run on the PLC only when you build and upload them: look through a template from someone else before you use it on a real plant.

## Notes

- A template may carry its texts in several languages; the start window shows them in the language Studio runs in, and in English where a text is missing.
- Show in folder and Delete template … work on your own templates. Projects made from a template are not changed when the template is deleted.
- The format is described in `templates/README.md` in the Procerion repository.
