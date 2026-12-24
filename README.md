# YaKluu

A private chat and calling app for Mac and Windows. Messages go straight from one
computer to the other, encrypted end to end, with no server in between.

This repo has two apps:

- **YaKluu**: encrypted direct messages with names, profile pictures, replies,
  reactions, every emoji, pins, edits, photos, videos and files, and calls
  between the two computers with voice, screen share and camera, and 30 games
  to play in a chat.
- **YaKluu Connection Test** (stage 0): a tiny app that checks whether your two
  computers can connect directly.

Design: [`docs/superpowers/specs/2026-12-08-private-chat-design.md`](docs/superpowers/specs/2026-12-08-private-chat-design.md).

## YaKluu app

### Install

On GitHub, open **Releases** and download the file for your computer from the
latest one:

- Mac: the `.dmg`
- Windows: the `-setup.exe` (not the `.msi`: updates replace the `-setup.exe` kind)

The first launch shows the same one-time security warning as the connection test.
See [First launch](#first-launch) below. On a Mac, YaKluu also asks once for
keychain access: choose **Always Allow**. That's where it keeps the key that
unlocks your messages.

### Updating

Open **Settings** and press **Check for updates**. If there's a newer version,
press **Update and restart**. YaKluu never checks or restarts on its own.

Every update is signed with YaKluu's own key, and the app refuses one that
isn't, or one that's older than what you have. On a Mac, the first launch after
an update may ask for keychain access again: choose **Always Allow**.

If you installed the `.msi` on Windows before updates existed, uninstall it and
install the `-setup.exe` once.

### Voice setup

**Settings → Voice** gets your computer ready for calls: pick your microphone
and speaker, watch the mic level, record a few seconds and hear how you'll
sound, and run the **Echo check** (with speakers, not headphones). Choose
**Open mic** or **Push-to-talk** and press the key or mouse button you want;
it works while a game is in front and the game still gets the key.

On a Mac, YaKluu asks for **Microphone** access, and push-to-talk needs
**Input Monitoring** (System Settings → Privacy & Security). After an update,
if either stops working even though it's switched on, switch YaKluu off and on
again there. YaKluu tells you when it can't use one of them.

### Calls

Open a chat and press **📞** at the top. The other computer rings with a popup
and a ringtone; they press **Accept** or **Decline** (Esc doesn't decline). Both
apps must be running and on version 0.3.0 or newer; if theirs is older, YaKluu
says so. During a call, the bar at the top of the chat shows the time, the
connection, and **Mute**, **Deafen** and **Leave**. Your push-to-talk setting
from Settings → Voice applies during calls.

A call keeps going when you switch chats or close the window: while a call is
ringing or on, closing the window minimizes it instead of hiding it. Quitting
YaKluu ends the call. If the connection drops, YaKluu reconnects for up to 15
seconds before it gives up. Each call leaves a line in the chat (kept on that
computer only), and a missed call counts as unread. Phones can't take calls:
they only get the "Incoming call" and "Missed call" notifications.

#### Screen share and camera

During a call, **🖥️ Share screen** opens your computer's picker: share a whole
display or a single window. **Stop sharing** ends it, and so does closing the
shared window. **📷 Camera** turns your camera on and off. What the other person
shares shows under the call bar; **⛶ Full screen** (or a double-click) fills the
screen, and Esc leaves. Hanging up stops both.

Settings → Voice → **Screen share quality** is **1080p60** (the default) or
**720p30**. Over the backup relay, screen share is limited to 720p30 and the
camera to 480p30, and quality drops for a moment when the connection is busy.
Video goes over the same encrypted connection as the call.

On a Mac, the first share asks for permission. If YaKluu isn't allowed, open
System Settings → Privacy & Security → Screen & System Audio Recording, switch
YaKluu on, then quit and reopen YaKluu. The camera asks the first time too.

If **Check for updates** says an update is being prepared, the new version was
just published and its files are still being built. Try again in a few minutes.

### Add each other

1. Open YaKluu. Read **How YaKluu works** and press **Got it**. You can open it
   again any time from ⚙ Settings.
2. In ⚙ Settings, set your name and, if you want, a profile picture.
3. Press **＋** next to "Direct messages". Press **Copy my code** and send the code
   to each other any way you like (the codes aren't secret).
4. Paste their code, give them a nickname if you want, and press **Add**.
5. Compare the four groups of safety numbers out loud, for example on a phone call.
   If they match on both screens, press **They match**.

### What you'll see

- **DIRECT** (green): your computers are talking straight to each other.
- **RELAY** (amber): you're connected through the free backup relay. It's slower, and
  later calls are limited to 720p, but messages are still end-to-end encrypted. A
  green "Direct connection restored" note pops up when the direct path comes back.
- **OFFLINE**: the other computer is off. Messages show **⏳ waiting** and are sent
  as soon as you're both online, even if you restart the app in between. They
  change to **✓✓ delivered** when they arrive.
- **N / 1000 messages kept**: each chat keeps its latest 1000 messages, and older
  ones are deleted from both computers. 📌 Pinned messages and ones with photos, videos
  or files are always kept and don't count. (GIFs do.)

Closing the window keeps YaKluu running in the tray (menu bar on Mac), so messages
keep arriving. To quit for real, use **Quit YaKluu** in the tray menu. YaKluu
starts when you log in; you can turn that off in your system's login items.

### Photos, videos and files

- Press **📎** next to the message box, drop files on the window, or paste a
  picture. Up to 10 files per message, each up to 100 MB; a caption is optional.
- Photos show in the chat (click one to see it big; ← → step through, Esc closes),
  videos play in place, and anything else shows as a card with **Save**.
  Right-click an attachment for **Save as…**.
- **📁** at the top of a chat lists everything sent in it: search by name or by what was
  written with it, show only photos and videos or only files, save a copy, or click one
  to see it in the chat. They're never cleared; they take up disk space until you delete
  their message.
- Files go straight from one computer to the other, encrypted, and stay encrypted
  on disk. A transfer that's cut off carries on where it stopped. Every file is
  checked when it arrives; one that doesn't match is fetched once more, then
  shows **Retry**.
- On a Mac, iPhone photos (HEIC) are sent as JPEG and iPhone videos as MP4, so a
  Windows computer can show them.
- Saved copies are ordinary files outside YaKluu: they stay until you delete them.

### GIFs and link previews

- Press **GIF** next to the emoji button. **Search** shows what's trending and
  finds GIFs as you type; click one to send it. Hover a result and press **★** to
  keep it in **Favorites**. **Uploads** keeps GIF files you add from your computer
  (up to 10 MB each). Right-click a GIF in the chat for **Add to favorite GIFs**.
- A GIF you send travels to the other person like a photo. Their app never
  contacts the GIF service.
- Type or paste a link and a preview card appears above the message box after a
  moment. Press **✕** to send without it. Your computer makes the card, so the
  other person's app never opens the link.
- YouTube links get a **▶** button. Nothing loads from YouTube until it's pressed,
  and then it uses youtube-nocookie.com.
- **Settings** has a switch for each, both on to start with. Searching sends
  what you type and your internet address to [KLIPY](https://klipy.com).
  Previews let the linked site see your internet address.
- GIF search needs a free KLIPY app key, built into the app. Without one, the
  **Search** tab is hidden, and Favorites and Uploads still work.

### Your own emoji

- **Settings → Your emoji → Add emoji** turns PNG, JPEG, GIF or WebP pictures into
  emoji, named after their files. Animated ones stay animated. You can have up to 200.
- Both of you can use each other's: they're in the emoji picker (**😊**) under **Your
  emoji** and the other person's name, for messages and reactions, on your phones too.
  Typing `:name:` works as well.
- If you both have one of the same name, theirs shows up as `:name~2:`.
- Renaming or deleting one doesn't change messages already sent.
- They travel straight between your computers, encrypted. Both computers need a
  version of YaKluu with this; an older one shows `:name:`, and messages it got
  before updating stay that way.

### The vault: sharing files for work

- **🗄️ Vault** in the sidebar holds files you and your contacts send each other to keep:
  maps, builds, scripts, art. Drop files or whole folders on the page (or press **Add
  files**), pick who they're for, and add a folder name or a note if you like.
- They land on the other computer by themselves, encrypted, with no link to send. Each
  file says whether it's waiting, on its way or **Delivered**.
- Adding a file with the same name to the same folder makes a new **version**; the older
  ones stay one click away.
- **🔗 Link a folder** shares a folder of yours live: whatever you put in it, change or
  delete shows up on the other side within seconds, with nothing to add or send. For each
  person, choose **Can view** or **Can edit** (their changes come back into your folder);
  change it or stop sharing any time.
  - On their side it's a card in the vault. They can save single files from it, or press
    **Keep on this computer** for a folder on their disk that follows yours. With **Can
    edit**, what they delete in it is deleted in yours too (to your Trash).
  - With **Can view**, what they change in their copy stays with them. If you let them edit
    later, YaKluu asks them before anything from before that goes to you.
  - If you both change the same file at once, both versions stay: the other person's gets a
    name like `map (Sofía's copy).rbxl`. What the other person deletes goes to your Trash or
    Recycle Bin. Stopping deletes nothing, and the other person is told.
  - Hidden files (names that start with a dot, such as `.env` and `.git`), `node_modules`
    and links are never shared.
- **⬇** saves a copy to Downloads and shows it there; a folder comes back with its
  folders inside. Nothing is ever opened or replaced for you.
- **There's no server in between**, so a file travels while both computers are on with
  YaKluu open, and picks up where it left off if the connection drops. After that you
  both have it.
- Up to 2 GB per file and 1000 files per person. Files over 500 MB, or once someone's
  files here pass 10 GB or your disk runs low, wait for you to press **Download**.
- **When a disk is almost full** (a file would leave less than 500 MB), files wait instead
  of failing: a bar at the top says how many, and whoever sent them sees that your disk is
  full. They come by themselves once there's space.
- The vault keeps its own encrypted copy, so a 1 GB file takes 1 GB on each computer.
  Removing yours never deletes a copy the other person already has.
- It's on computers only, and both need a version of YaKluu with it. Only open files
  from people you trust, as with any download.

### Group chats

- **👥** next to **＋** in the sidebar makes a group: give it a name and pick up to 9 of
  your contacts. It shows up on their computers by itself.
- It works like any other chat, on your phone too. Every message says who wrote it, and
  yours says who hasn't got it yet ("waiting for Pablo").
- People in a group don't have to be each other's contacts. They can only talk there: for
  private messages and calls, add them with **👥 → Add contact** in the group.
- **Whoever is on passes messages along.** If Sofía wrote while Pablo was off and has gone
  since, he gets it from anyone else in the group. There's still no server.
- Whoever made the group can rename it and add or remove people. Anyone can leave.
  Someone added later sees the messages from then on.
- Everyone needs this version of YaKluu. Someone on an older one gets the group's messages
  once they update.
- Calls and the vault are still between two people, and groups are made and changed on a
  computer, not on a phone.

### Games

- Press **🎮** next to the message box, or type `/` for the list. There are 30, for two
  people, and many for a group:
  - **Party:** Truth or Dare, Would You Rather, Never Have I Ever, Most Likely To, This or
    That, How Well Do You Know Me?, Two Truths and a Lie. Pick a mode: Friends, Family,
    Couples or 18+. Each mode has over a thousand questions of its own, and a chat doesn't
    get the same one twice until it's been through them all.
  - **Words:** Word Duel, Hangman, Word Hunt (words in English or Spanish), Trivia, Draw and
    Guess.
  - **Board games:** Four in a Row, Tic-Tac-Toe, Chess, Checkers, Reversi, Sea Battle, Dots
    and Boxes, Mancala, Pairs.
  - **Cards and quick ones:** Last Card, Five Dice, Rock Paper Scissors, and races for the
    best time or score.
  - **Fast ones:** Snake Duel, Block Battle, Ping Pong. You all need to be there for these.
- The rest wait for you: make a move, close YaKluu, and go on when the other person has
  moved. **🎮** next to a chat's name means it's your turn.
- Commands: `/chess` or any other game (`/truth couples 20` sets it up too), `/flip`,
  `/roll 3d6`, `/choose pizza, sushi`, `/8ball will I win?`, `/shrug`, `/tableflip`.
- The 18+ questions are flirty and spicy, not graphic. Everyone is asked once, on their
  own computer or phone, before they see any.
- Everyone needs a version of YaKluu with games; an older one shows a line of text.
- There's no server to keep the cards secret, so a changed app could peek.

### On your phone

YaKluu also runs on your iPhone as a free Home Screen web app that connects to
YaKluu on your own computer. See [`docs/iphone-install.md`](docs/iphone-install.md).

## Connection test

### What the test does

You each open the app and swap codes. The app connects your two computers and
measures three things: whether the connection is **direct** or has to go through
the backup **relay**, the delay between you, and your upload and download speed.
It takes under a minute.

### Download

On GitHub, open **Actions**, click the latest successful **build** run, and
download the file for your computer under **Artifacts**:

- Mac: `yakluu-conntest-macos` (contains a `.dmg`)
- Windows: `yakluu-conntest-windows` (contains a `.msi` and a `-setup.exe`; either works)

### First launch

The app isn't signed by Apple or Microsoft (that costs money), so each computer
warns you once.

**Mac:** open the `.dmg` and drag the app into Applications. Try to open it; macOS
will block it. Go to **System Settings → Privacy & Security**, scroll down, and click
**Open Anyway**.

**Windows:** run the installer. If a blue "Windows protected your PC" box appears,
click **More info → Run anyway**.

### Running the test

1. Both of you open **YaKluu Connection Test**.
2. Copy your code and send it to each other. Any messenger is fine, because the
   codes aren't secret.
3. Paste your partner's code and press **Pair**.
4. Read the four groups of numbers out loud to each other (on a call, for example).
   They should match. If they don't, re-copy the codes.
5. One of you presses **Start test**. The other just leaves the app open.
6. Screenshot the result and share it.

### What the results mean

- **Direct connection ✓ Calls and screen share can run at full 1080p60.**
  Your computers can talk straight to each other.
- **Connected through the backup relay. Messages will work, but calls are limited to 720p.**
  Your internet providers block direct connections, so traffic goes through a free
  relay. The relay can't read anything; it's just slower.
- **Partly direct. Run the test again in a minute.**
  The connection was still upgrading. Try again.

If it says it couldn't reach your partner, make sure both apps are open and paired
with each other's codes.

## For developers

```bash
cargo test --workspace                            # Rust tests
cd apps/yakluu && npm ci && npm run tauri dev     # run YaKluu
cd apps/yakluu && npm run build && npx playwright test   # UI tests (screenshots in test-results/)
cd apps/conntest && npm ci && npm run tauri dev   # run the connection test
```

Linux needs `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev` to build.

GIF search uses a free [KLIPY](https://klipy.com/developers) app key, read at
build time from `YAKLUU_GIF_KEY`. CI takes it from the repository secret
`KLIPY_KEY`, and builds without the key simply hide GIF search.

## Code signing policy

Windows releases will be signed for free by [SignPath.io](https://about.signpath.io),
with a certificate from the [SignPath Foundation](https://signpath.org).

- Every signed file is built by GitHub Actions from this repository's source code.
  Nothing built on a personal computer is ever signed.
- Committers and reviewers: [MarblesAreCools](https://github.com/MarblesAreCools)
- Approvers: [MarblesAreCools](https://github.com/MarblesAreCools)
- Each release is approved by hand before it's signed.
- All team members use two-factor authentication on GitHub and SignPath.

## Privacy

YaKluu doesn't collect, send or store any data about you, except what you choose
to send to your own contacts. There are no accounts, no analytics and no YaKluu
servers (GIF search and link previews, both optional, are described under
[GIFs and link previews](#gifs-and-link-previews)). Messages go straight from
your computer to your contact's computer,
end-to-end encrypted. If a direct connection isn't possible, they pass through a
free public relay run by [n0](https://n0.computer), which can see that two
computers are connected but can't read anything. Your messages are stored only on
your own computer, encrypted, with the key kept in your system keychain.

## License

[MIT](LICENSE). The word lists come from [other people's work](THIRD-PARTY.md), also MIT.
