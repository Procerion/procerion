---
title: The assistant
category: studio
keys:
---
The assistant is a chat in Studio that helps you through the whole project: planning, I/O mapping, ST code, build errors, upload and testing. It uses Claude from Anthropic or a local model in Ollama.

## Getting started

- Open it with View → Assistant, or Ask the assistant … on the same tab.
- Press Settings in the panel and paste an API key from Anthropic. It is stored in the system keyring, never in the project. The environment variable ANTHROPIC_API_KEY is used when it is set.
- If nothing should leave the machine, choose Service → Ollama (local model) in Settings and a model that supports tools, for example qwen3:14b. Ollama needs no key.
- Write a question and press Enter. Shift+Enter adds a line.

## What it can do

- Read the help pages and examples, and answer with the same button names Studio shows.
- Suggest a project template from the start page and read its README and sources, so you can start from a working program.
- With Claude: make and change the whole project. It works on a draft, a copy of the project as it is open in Studio, and can write ST, draw FBD, Ladder and SFC, make operator screens (HMI), alarms, recipes, traces and tests, add a PLC and libraries, and set up the tasks.
- Check, build, test and simulate the draft on your computer before it shows you anything. Nothing is uploaded, and your own last build stays.
- Show all of it as one proposal, with what is new, changed and removed. Click a changed ST source to see it line by line. Take in puts it into the project, Take back removes it again as long as you have not changed the project since, and Reject throws the draft away.
- Read the errors and warnings, the Watch values and which variables are forced, while you test. It cannot write to the PLC or force.
- With a local model in Ollama: read the project, check and trial-build ST, and propose a change to Main or one ST object at a time. Apply the change puts it in, and Ctrl+Z undoes it.

## Good to know

- A proposal is not saved: save the project when you have taken it in. If you are connected to the PLC, taking a proposal in disconnects; the program on the PLC is not changed.
- If you change the project while the assistant works, the card says so before you take the proposal in.
- To try the program without a PLC, take the proposal in and press Simulate.

## What it cannot do

- Save, upload, force, or start and stop the controller. You do that yourself.
- Set up I/O modules, couplers and KNX. You do that in the Device view.

## Privacy

- With Claude, your questions and what the assistant reads are sent to Anthropic. With Ollama on this machine, nothing leaves it. Passwords and keys are never sent.
- The conversation is stored locally per project file in .studio/assistant, so you can go on next time. New conversation deletes it.
- If you turn off Let the assistant read the project and the messages, it only sees the help and what you write.
- See also [[GETTING_STARTED]] and [[WATCH]].
