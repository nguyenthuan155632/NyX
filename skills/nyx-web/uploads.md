# Uploading a file

Read [SKILL.md](SKILL.md) first: the rules there hold here too.

```sh
nyx web click REF --file PATH   # click an upload button and give the page this file
```

Give the file with the click on the page's upload button, or on its file field:
`nyx web click e8 --file logo.png`. It works with `--at X,Y` as well, and with
`--read`, `--until-text`, `--until-gone` and `--timeout`. Repeat `--file` for
more files, if the page takes several.

- `needs-permission p1  give “logo.png” to example.com`: nothing was clicked
  yet. Wait for the person: `nyx web wait p1 --timeout 120`. If the button also
  submits a form, that is a second prompt.
- `ok  “Upload”, clicked e8 “Choose file”, gave “logo.png” to example.com`: the page has the file. Whether
  it accepted or sent it is for the page to say: `read` it.
- `note  the page asked for no file, so “logo.png” was not given`: that was not
  the button that asks. Read the page and find the right one.
- `error  the page asked for a file, …`: you clicked without `--file`. Click
  again with it. Only give files the person wants on that site.

A folder can only be chosen by the person, once they take over.
