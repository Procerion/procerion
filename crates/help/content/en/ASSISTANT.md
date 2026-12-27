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
- Read the project: devices, objects, ST sources, FBD and Ladder, and the errors and warnings from the ST check and the build.
- Check a proposal with the same check as Check ST before you see it, without changing the project.
- Make a trial build with the real compiler for your controller, of a proposal or of the project as it is, to find what Check ST cannot. Nothing is uploaded and your own last build stays.
- Read the Watch values and see which variables are forced while you test. It cannot write or force.
- Propose a change to Main or an ST object. You see the change line by line and choose Apply the change or Reject. A change you apply can be undone with Ctrl+Z.

## What it cannot do

- Save, keep a build, upload, force, or start and stop the controller. You do that yourself (Build, Upload build and start).
- Change FBD and Ladder.

## Privacy

- With Claude, your questions and what the assistant reads are sent to Anthropic. With Ollama on this machine, nothing leaves it. Passwords and keys are never sent.
- The conversation is stored locally per project file in .studio/assistant, so you can go on next time. New conversation deletes it.
- If you turn off Let the assistant read the project and the messages, it only sees the help and what you write.
- See also [[GETTING_STARTED]] and [[WATCH]].
