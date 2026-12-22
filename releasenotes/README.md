# Writing release notes

Add a note in the same pull request as a change users will notice.
Internal changes can skip this step.

## Write for the person using NinjaLooter

Start with what someone can do or the problem they’ll recognize. Aim for
one or two short sentences per bullet. For a new option, say where to find
it and whether it starts on. If an upgrade needs action, lead with that step.

Use **bold** for controls, **→** for menu paths and backticks for commands,
settings and filenames. Leave out issue numbers, commit IDs and
implementation details.

For changes to bidding or rolls, explain what the raid leader does and
what counts. If a save format changes, say which files to keep.

- **Good** — A roll of zero counts as the player’s first roll. Rerolls are ignored.
- **Too vague** — Updated roll handling.

## Add a file

Run `reno new saved-pop-roll` from the repository root. Keep the generated
suffix and replace the template with only the sections you need.

You can also write the file by hand without Reno or PyYAML. Use a short
slug and a fresh 16-character lowercase hexadecimal suffix, for example
`releasenotes/notes/saved-pop-roll-a4c27e1b3d905f68.yaml`.
To generate a suffix with the Python standard library, run
`python -c "import secrets; print(secrets.token_hex(8))"`.

Use `features` for new capabilities, `fixes` for bugs and `other` for
removals, upgrade tips and compatibility changes. Each section holds a
list of Markdown strings. The workflow adds the headings and bullets.

```yaml
features:
  - "Use a saved `/who` for a population roll. Select a tick in **Attendance Logs** and click **Use for Pop Roll**."
```

For a fix, name the symptom and when it happened.

```yaml
fixes:
  - "Alerts no longer go silent during long raids."
```

Check the [pull request preview](../.github/workflows/release-notes.yml).
Keep the file in Git after release. Create a new file for each later change.

## How notes reach a release

The [release workflow](../.github/workflows/release.yml) uses Reno to
collect notes from the tagged commit.

- A release candidate covers changes since the previous candidate in the
  same series. The first candidate starts from the previous stable release.
- A stable release combines changes since the previous stable release.
  The `notes/rollup/` directory holds stable-only highlights from earlier
  candidates that predate this workflow. Add new files directly to `notes/`.

Keep recurring setup instructions in
[the release footer](../.github/RELEASE_FOOTER.md).
