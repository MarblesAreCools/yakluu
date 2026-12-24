# Games in chats: design (2026-12-24)

**Intent.** Something to do together, not just talk: "make it more fun than Discord". The
user asked for 20 to 30 games built in, party games with modes (family, friends, couples,
18+) and a ton of questions each, quick commands, playable on the iPhone, and an app that
stays at 100 to 200 MB. The rest was left open ("surprise me").

## What people get
- A **Games** button next to the message box, and commands: `/` lists them, `/chess`,
  `/truth`, `/flip`, `/roll 2d6`.
- A game is a card in the chat. It opens on its own page in the app, for two or a group.
- **Most games wait for you.** Make a move, close the app; it's there when they're back.
  Fast ones (Snake, Block Battle, Ping Pong) need both to be there.
- Party games never repeat a question in a chat until the set has run out.
- 18+ sets are off until each person says they're an adult and wants them. They're
  spicy, not graphic.
- The same on the phone, by touch.

## How it works
- **A game starts as a message** with a `game` field: which one, a random seed, who plays
  in what order, and the options. An older app shows the text ("🎮 Chess ...").
- **Moves are events** (`EventBody::Move {game, n, data}`), sent through the same queue as
  messages: encrypted, kept while the other is off, passed on and signed in groups.
  Older apps would lose them, so they wait until the other side's Hello says 3.
- **The core doesn't know the rules.** It stores who made which move (`game_moves`: message,
  author, n), checks sizes and that the game is in that chat, and drops the moves with
  the message.
- **Everyone works out the same game.** A game is a pure function: `setup(seed, players)`
  and `act(state, player, move)`, which refuses what the rules don't allow. Moves may
  arrive in another order on another computer, so the page plays them all again in one
  fixed order: the lowest seat whose next move is allowed goes first, until none is.
  The result depends only on which moves exist.
- **Fast games** send small notes beside the queue (`Frame::Play`), never stored and
  dropped if nobody's there. Whoever started the game runs it; only the result is a move.
- **Size.** Boards, cards and icons are drawn in code; no pictures or sounds are shipped.
  Each game and each set of questions loads only when it's opened.

## Fairness
There's no server to keep secrets, so each app could know the other's cards. The page
never shows them; someone who changes their app could look. Fine among friends.

## Names
Uno, Tetris, Wordle, Battleship, Yahtzee and Connect 4 are other companies'
names, and the repository is public. The games have their own: Last Card, Block Battle,
Word Duel, Sea Battle, Five Dice, Four in a Row. The old names still find
them in the list and as commands.

## Non-goals
Playing with strangers, rankings, money, playing against the computer, watching.
