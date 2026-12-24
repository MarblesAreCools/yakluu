# Group chats: design (2026-12-24)

**Intent.** One chat with several people at once, such as the user and the people they
build with, instead of telling everyone the same thing one by one. The user left the
shape open ("surprise me"), so the choices below are mine.

## What people get
- **New group** next to Add contact: a name, and people picked from your contacts (up to
  10 in all). It appears on their computers by itself.
- It works like any other chat: text, replies, edits, deletes, reactions, pins, photos,
  videos, files, GIFs, link previews, custom emoji, unread counts, notifications, and it's
  on your phone too. Each message shows who wrote it; a reaction shows who reacted.
- **People in a group needn't be each other's contacts.** Their computers find each other
  through the group. It doesn't make them contacts: no private messages, calls or vault.
- **Messages get around.** Everyone's computer passes on what it has. If Sofía wrote while
  Pablo was off, and Sofía is off when Pablo comes back, he gets it from mine.
- The person who made the group can rename it, add and remove people. Anyone can leave.
- My message says who still hasn't got it ("Waiting for Pablo").
- Notifications: "New message from Sofía (Map team)". Never content.

## Non-goals
Group calls and screen share, a vault shared by a group, changing who runs a group,
managing groups from a phone, showing earlier messages to someone added later.

## How it works
- **A group is a chat key.** A 32-byte id stands where a contact's key would, so
  messages, pins, unread counts, trimming to 1000 and phones work as they do now.
- **Signed events.** Every group event is signed with its author's identity key (Ed25519,
  with its own prefix so it can't be mistaken for another signature). A member can pass
  on another's event, but not change or invent one.
- **Ids say who made them.** A group's id is a hash of its creator's key and a random
  number; the ids of events, messages and files end in a mark of their author. So nobody
  can make a group that passes for a person, or use up the id of what someone else is
  about to say. If a private message already took such an id, the real one replaces it.
- **Passing on.** The author queues an event to each member in the existing outbox. Whoever
  gets it for the first time queues it, unchanged, to the others except its author and
  whoever sent it. Ids already seen are acked and dropped. Queues keep their order, so
  nobody gets an edit before its message, or a message before the change that let its
  author in.
- **One person decides who's in.** The creator's `Info {name, members, rev}` with the
  highest `rev` counts. No conflicts to settle. If the creator leaves, the group goes on
  with the people it has.
- **An unknown group is taken in only from a contact who made it**, and only with me in it.
  From anyone else the invitation stays unconfirmed with its sender, with all that follows
  it, until they're added. The same if there's no room for another group.
- **Joining** shows messages from then on. **Leaving** sends `Leave`; everyone drops that
  person at once. The list says since which `rev` each person is in, and `Leave` repeats
  it, so a goodbye that comes late can't take out someone who was asked back. Someone removed is told, keeps what they had, and can't write any more.
- **Names.** The list carries the names people gave themselves, never my nicknames for
  them. A changed name goes round as an event.
- **Connections.** The messenger keeps a session with every contact and every member of my
  groups. From someone who isn't a contact only group events, custom emoji and requests
  for a group's files count.
- **Files.** A group's file may be asked of any member, starting with its author, and is
  given only to members. An author who left is passed over. One download of each file at a time.
- **Older apps** would skip and lose group events, so `Hello.version` goes to 2 and group
  events wait in the outbox until the other side says 2.

## Approaches
1. *Signed events passed on by everyone* (chosen): works whoever is off, with no server.
   Costs each message being sent up to n×n times, which is nothing for 10 people.
2. The author sends to each member directly: simplest, but two people who are never on at
   the same time never hear each other.
3. The creator's computer relays for everyone: no copies, but the group is dead whenever
   that computer is off, and it could change what others wrote.

## Limits
10 people, 50 groups (deleted ones don't count). What others said waits here for someone
who's off up to 5000 events or 50 MB, then the oldest go; its author still keeps it for them. A name up to 50 characters. Someone removed at the very moment they
write may have that message shown to some and not others.
