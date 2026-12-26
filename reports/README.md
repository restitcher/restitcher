# Problem reports

"Something look wrong?" in the app, or on its web page, sends a report here: a small [Cloudflare Worker](https://developers.cloudflare.com/workers/) that takes it in and stores it.

## What happens to a report

- The app sends something only when you press **Send**. It doesn't count anything or send anything in the background. Once a day it fetches the list of new
  versions from GitHub, the same one for everybody, without a word about you or your plugins. You can switch that off under Formats.
- Before that, it shows you every word that will be sent. The picture can be left out. The design file is only added if you switch it on.
- Folder names and the name of your file are taken out of the messages. If you send the design file, its name goes with it.
- Reports can't be read from outside. Only the people who work on Restitcher read them, to find and fix the problem.
- Everything is deleted by itself after 90 days. If you left an email address, it is only used to answer you, and it is deleted with the report.
- Your internet address isn't stored with the report. To hold back floods, Cloudflare counts a scrambled form of it for a minute.

You'd rather write in public? [Open an issue](https://github.com/restitcher/restitcher/issues/new), but please don't attach designs you bought or a customer's file.

## Limits

A design file of 5 MB, 3 reports a minute from one sender, and 200 a day from everyone together. That stays inside Cloudflare's free plan.

A browser only lets a web page send something here if the inbox agrees. It agrees to one page, `PAGE` in `worker.js`.

## Run it yourself

`worker.js` has no dependencies.

```
node --test reports/test.js            quick, with a pretend Cloudflare
cd reports && npx wrangler dev         the real thing, on your computer only
RESTITCHER_INBOX=http://127.0.0.1:8787/report cargo test -p restitcher-app a_real_inbox -- --ignored
```

To put it online: `npx wrangler deploy` in this folder, with a token that may edit Workers and Workers KV. The address goes into `INBOX` in
`crates/app/src/report.rs`; while that is empty, the app doesn't show the button. An entry named `paused` in the storage is the off switch.
