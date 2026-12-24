// Makes the word lists of Word Duel and Word Hunt (src/lib/games/words) from three npm packages, all MIT:
//   mkdir lists && cd lists && npm init -y
//   npm install an-array-of-english-words@2.0.0 an-array-of-spanish-words@2.0.0 most-common-words-by-language@3.0.14
//   node scripts/words.mjs <path to lists/node_modules>
// The answers already in five.ts stay where they are and new ones go to the end: games in chats
// say which one they mean by its place.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const LETTERS = "abcdefghijklmnopqrstuvwxyzñ";
const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const OUT = fileURLToPath(new URL("../src/lib/games/words/", import.meta.url));

/** No accents, but ñ is a letter of its own. */
const fold = (w) => w.toLowerCase().normalize("NFD").replace(/n\u0303/g, "ñ").replace(/[\u0300-\u036f]/g, "");
const list = (s) => s.trim().split(/\s+/);

// Never in a list at all.
const SLURS = {
  en: /^(nigg|fagg|fags?$|kikes?$|spics?$|gooks?$|coons?$|dykes?$|dago|wetback|chinks?$|trann(y|ies)|retards?$|retarded|cunts?$|darky|darkie|raghead|paki)/,
  es: /^(maricon|sudaca|bolleras?$|negrata|moracos?$)/,
};
// Fine to type, but the game never comes up with them.
const CRUDE = {
  en: /^(anal|anus|arse|ass(es|hole)?$|bastard|bitch|blowjob|bukk|bond(age)|boner|boob|booty|bra(s|less)?$|breast|busty|butts?$|cocks?$|condom|craps?$|crappy|cum(s|ming|shot)?$|damn|dicks?$|dild|drug|erect|erotic|escort|fatt|fist(s|ing)$|gangb|handj|hentai|lingerie|mistress|fetish|fuck|gay|genital|goddam|hell$|heroin|homo|hooker|horny|incest|jerk|killer|kinky|lesb|milf|murder|naked|nazi|negro|nigg|nipple|nude|nudi|orgas|orgy|panti|penis|piss|poop|porn|prick|pubic|puss|queer|rap(e|es|ed|ing|ist)$|rectal|semen|sex|shem|shit|slave|slut|sperm|spank|strip|suck|suicid|swinger|terroris|testic|thong|tit(s|ties|ty)?$|topless|tranny|turd|twat|twink|urin|vagina|vibrat|viagra|virgin|voyeur|whor|xanax)/,
  es: /^(anos?$|bastard|caca|cabron|cag|capullo|carajo|cocaina|coger|coges?$|cojon|cono?s?$|coñ|chup|culo|drog|estupid|excit|foll|gay|gilip|heroina|idiota|imbecil|jod|judi|lesbi|mamad|mamon|mear|maric|mier?da|nalg|nazi|negr|orgas|orin|pech|pedo|pendej|pene|perras?$|pezon|pis$|polla|porn|prostit|puta|puto|ramera|semen|sex|suicid|tarad|tet|trase|vagina|verga|viol|zorra)/,
};

// Names, computer words and such: they'd be unfair to look for.
const NO = {
  en: list(`abuse adobe autos babes balls barry belle betty bible billy blogs bobby bucks burke bytes carol chevy chile china cisco cited cohen colin congo corps costa
    craig danny devel devon derby diana diane discs disks donna dover ebook elite emacs euros fibre fonts gamma gonna gotta harry henry holly honda honey index india indie
    intel inter james japan jenny jerry jesse jesus jimmy johns jones kelly kerry kills kinda laden laura leone lewis linux logan login logos louis males mambo manga maria marks milfs
    moses nancy niger nodes oscar paris perry peter playa ralph regex rover roger sally sigma simon smith sonic spain specs stats swiss texas theta tommy toner trans tumor tyler
    units vegas wales wanna watts welsh whats xerox yahoo filed genes grams holds linda lance reads refer seeks sends feeds keeps helps looks tells takes makes gives goods
    links pairs ports peers users items lists types terms sizes sorts tasks tests texts codes files modes menus mails pages posts plots polls pools racks ranks rates
    alan alaska albert angola anna apollo auburn bailey barbie benjamin berlin beth biol bios bolivia bool brad brazil bristol brussels cant carl carmen casa cayman celebs char charlie
    ciao cole collins colorado comm comp conf cons cyprus dale danish dans dell docs earl egyptian emma eric exec expo ford franklin freeware fuji geneva gibson gilbert glen google graham
    greece guinea hamburg harper hart hist holland hong ibid isle jake jane java jean jeff jersey jill john johnny johnson jordan joseph josh judy keno kent kirk kyle lang latina latinas latino
    lite luke madison madonna mali marc marshall martin mary matt medicaid medicare ment mesa michael michigan mike mods morgan morocco morris murphy murray myrtle myspace nelson newton nick
    nirvana norman orleans oxford panama patrick paul phoenix portland quebec rand robin rogers russia ruth sans scotia sean sept shanghai sharon siemens sims somerset spas spencer steven stevens
    teddy terry thee thou thru tiffany timothy travis tribune troy valium victor victoria vids vienna virginia voip wang warcraft ward warren webster weblog weblogs wiki william williams wright yale yang york`),
  es: list(`allen apolo bajes blues bruce bruno buñes carla carlo colin corea creed diana diego echen eches elfos filme flash grand grant green grial hanzo henry india indio james
    japon judas julia lance lucas maria mario orcos paris paula pedro polis ramon rehen ringo robin roman romeo rusia ruso rusos simon suiza vegas villa verme venid miles
    adrian alan amelia barbara benjamin berlin brasil bree carlos carmen carolina chao chau claudia dallas data date dean enrique gilbert graves gray grey helena irlanda jade jane jersey
    jordan juan lady lola lord luis marion martin milord miranda miss montana napoleon nasa norman oren pamela patricia paul pete ring rita robinson rose samuel santiago sara sarah steve
    susan teresa texas thomas thor tina tony valentin victor victoria virginia washington william wilson york
    gases gorda maten matas metan`),
};
// Common ones the frequency list doesn't have.
const MORE = {
  en: list(`abide acorn agile agony aisle alley aloof amaze amuse ankle apron ashes attic avert await awake awoke bagel baggy bathe baton beard beefy beige bison blaze bleak bleed bliss bloat
    blown bluff blunt blurt blush boast bossy bound boxer brace braid brawl bribe brink brisk brood broom broth brunt brute budge bulge bulky bully bumpy burnt burly bushy cacti canoe caper carve
    chalk champ chant chasm cheek cheer chili chill chime chirp choke chord chore chunk cider cinch clamp clang clash clasp cling cloak clown cluck clump cobra cocoa comet comma couch cough crane
    crank crate crave crawl craze creak creep crepe crisp croak crook crumb crush crust curly curry curse curvy dandy decay decoy deity demon diner ditch ditto diver dizzy dolly donut dough drape dread
    drift droop drown dusty dwarf dwell eager easel eaten elbow elope ember envoy equip erase erupt evade evict evoke exile expel fable faint farce feast fetch fiend fiery filth flair flake flank flare flask
    flick fling flint flirt flock flora floss flown fluff fluke flunk flute foamy foggy folly foyer frail freak freed fried frill frisk frown froze fudge fungi furry gauze gecko geese ghoul giddy
    gland glare glaze gleam glide gloat gloom gloss glove goofy goose gorge gourd grape grasp grate gravy graze greed greet grief grime grimy grind groan groom growl gruel gruff grunt guava
    guilt gully gusto gusty harsh haste hasty hatch haunt havoc hazel hedge heist heron hinge hippo hitch hoard hound hover husky hutch hyena icing igloo imply infer inlet jaunt jelly jiffy joker jolly
    joust juicy jumbo jumpy kayak kebab khaki kiosk knack knead kneel knelt koala lapel larva lasso latch leafy leaky leapt leash ledge leech lemur lever lilac limbo llama lofty lousy loyal lucid lumpy
    lunar lunge macaw mango manly marry melon messy midst mimic mince minty mirth miser misty mocha moist molar moldy mommy moose moody mossy motto mound mourn mower mucus muddy mulch mummy mural murky
    mushy nacho nanny navel needy nerdy nifty ninja ninth noisy nomad notch onset optic otter ounce outdo pagan panda parka parry pause paved peach pecan pedal perch peril perky petal petty piggy
    pinch pinky piper pixie plaid plank plead pluck plumb plume plump plush poach polka poppy porch pouch prawn prone prong prowl prune pudgy puree purge pushy quack quail qualm quart quell quill quirk quota
    rabid rainy ramen raspy raven razor reign relic repay resin rhino rhyme rigid rinse ripen risen risky roach roast rodeo rogue roomy roost rowdy ruins rumba rumor rusty salsa salty sassy sauna savor savvy
    scald scalp scaly scant scare scarf scent scold scone scorn scour scowl scrap scrub seize shack shady shaky shard shave shawl shear sheen shiny shout shove shred shrub shrug shyly siege sieve silky siren
    skate skier skimp skull skunk slack slain slang slant slash slate sleek sleet slept slice slick slimy sling sloth slump slurp slush smack smash smear smelt smirk smoky snack snail snare snarl sneak
    sneer sniff snore snort snout snowy soapy sober soggy sooty spade spark spasm spawn spear spicy spike spill spite spoil spoon spout spree sprig spurt squat squid stain stair stale stalk stall stare
    stark stash stead steak steed steep steer stern stiff sting stink stoic stoke stomp stony stool stoop stork stout stove stray strum strut stump stung stunt suave sulky surly swamp swarm swear sweat sweep
    swell swept swine swirl swoop syrup tabby taboo tacky taffy tally talon tango tangy taper tardy tasty taunt tawny tease tempo tense tenth tepid thief thigh thorn throb thump thyme tiara tidal tipsy titan
    toast tonic topaz torch torso totem toxin tread troll troop truce tulip tummy tunic tutor twang tweak tweed tweet twine twirl ulcer unify unlit untie usher utter valet vapor venom verge vigil vigor
    viola viper visor vivid vodka vogue vowel wacky wafer waist waltz weary weave wedge weigh whack wharf whiff whine whisk widen widow wield wince winch windy wiper witty woken woozy wordy woven wrath
    wreak wreck wring zebra zesty`),
  es: list(`abeto ajeno aleta algas altar ancho ancla anden anexo añejo apego arcos arduo aroma arpon astro atlas atomo atroz audaz avena ayuno bache balsa bambu batir betun bizco blusa boina bombo borla
    brasa brisa brote bruma bucle bufon busto cacao caldo calva canas canoa caoba caspa cauce cauto cebra ceder cejas censo cesta cesto chivo choza cieno cifra cines cisne cloro cobre cocer codos cojin colmo
    comic coral cruda crudo cubos cunas cuota cupon debut dedal densa denso digna dique docil dorar dorso ebano encia erizo fauna fideo flaca flaco flora fluir forro fosil freir fresa fugaz fusil gaita
    ganso garra gemir gorro grifo guiar guiso hebra hiena hongo icono istmo jarra jarro jerga jugos labio latir lente leona lince llano mango manso mareo mazos mecer melon menta migas miope molar moler monja
    mueca mural muslo mutuo nabos naipe necio nevar ninfa nuera oasis obeso ocaso oliva opaco ostra oveja palco panal panda parra pavor peaje pecas pedal peine picar pinza piñon pizca polar potro pozos
    prado prosa pulga pulpo puñal rampa rapaz rasgo rayar remar remos resta roble rocio ronco rosal rugir rural savia secar sopas sudar suela surco tacos talon tapiz tecla tejer tejon tenaz tenue tibio
    tieso torso tosco trama trapo trigo tripa usual vejez verbo verja visor yegua yerno yogur zanja zarpa zurdo`),
};

/** Words as a tree whose equal branches are shared, one after another: an edge is 4 digits of 6 bits, for its
    letter (5 bits), whether a word ends there, whether it's the last of its node, and where the next node's edges start. */
export function tree(words) {
  const known = new Map();
  const node = (from, to, depth) => {
    const edges = [];
    for (let i = from; i < to; ) {
      const c = words[i][depth];
      let j = i;
      while (j < to && words[j][depth] === c) j++;
      const ends = words[i].length === depth + 1;
      edges.push([c, ends, j > i + Number(ends) ? node(i + Number(ends), j, depth + 1) : null]);
      i = j;
    }
    const id = edges.map(([c, e, n]) => `${c}${e ? "!" : ""}${n ? n.id : ""}`).join();
    let n = known.get(id);
    if (!n) known.set(id, (n = { id: known.size, edges, at: 0 }));
    return n;
  };
  const root = node(0, words.length, 0);
  // The root first, and nothing else starts at 0: that says there's nothing after an edge. A node
  // whose edges are the last ones of a longer node doesn't need its own.
  const tails = new Map();
  const nodes = [];
  let at = 0;
  for (const n of [root, ...[...known.values()].filter((n) => n !== root).sort((a, b) => b.edges.length - a.edges.length)]) {
    const ids = n.edges.map(([c, e, next]) => `${c}${e ? "!" : ""}${next?.id ?? ""}`);
    const there = n === root ? undefined : tails.get(ids.join());
    n.at = there ?? at;
    if (there !== undefined) continue;
    if (n !== root) ids.forEach((_, i) => tails.set(ids.slice(i).join(), at + i));
    nodes.push(n);
    at += n.edges.length;
  }
  if (at >= 1 << 17) throw new Error(`${at} edges are too many`);
  return nodes.flatMap((n) => n.edges.map(([c, e, next], i) => {
    const x = LETTERS.indexOf(c) | (Number(e) << 5) | (Number(i === n.edges.length - 1) << 6) | ((next?.at ?? 0) << 7);
    return [18, 12, 6, 0].map((b) => DIGITS[(x >> b) & 63]).join("");
  })).join("");
}

/** Sorted words, each as how many letters it shares with the one before, and the rest. */
export const pack = (words) => words.map((w, i) => {
  let n = 0;
  while (i && w[n] === words[i - 1][n]) n++;
  return n + w.slice(n);
}).join("");

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const dir = process.argv[2];
  const read = (...p) => readFileSync(join(dir, ...p), "utf8");
  const five = { all: {}, answers: {} };
  const old = existsSync(join(OUT, "five.ts")) ? (await import("../src/lib/games/words/five.ts")).ANSWERS : { en: "", es: "" };
  for (const [lang, name] of [["en", "english"], ["es", "spanish"]]) {
    const ok = (w) => /^[a-zñ]+$/.test(w) && !SLURS[lang].test(w);
    const all = [...new Set(JSON.parse(read(`an-array-of-${name}-words`, "index.json")).map(fold))].filter(ok).sort();
    const set = new Set(all);
    const common = [...new Set(read("most-common-words-by-language", "build", "resources", `${name}.txt`).split(/\s+/).map(fold))]
      .filter((w) => set.has(w) && !CRUDE[lang].test(w) && !NO[lang].includes(w));

    const unknown = MORE[lang].filter((w) => w.length !== 5 || !set.has(w));
    if (unknown.length) throw new Error(`Not in the ${name} list: ${unknown}`);
    const before = old[lang].match(/.{5}/g) ?? [];
    const answers = [...new Set([...before, ...[...common.filter((w) => w.length === 5), ...MORE[lang]].sort()])];
    five.answers[lang] = answers.join("");
    five.all[lang] = all.filter((w) => w.length === 5).join("");

    const hunt = all.filter((w) => w.length >= 3 && w.length <= 8);
    const good = common.filter((w) => w.length >= 4 && w.length <= 8).sort();
    writeFileSync(join(OUT, `hunt-${lang}.ts`), `// Made by scripts/words.mjs from the npm packages an-array-of-${name}-words 2.0.0 and most-common-words-by-language 3.0.14 (both MIT).
/** Words of 3 to 8 letters, as hunt.ts reads them. */
export const tree = "${tree(hunt)}";
/** Common ones, to say what nobody found: how many letters each shares with the one before, and the rest. */
export const good = "${pack(good)}";
`);
    console.log(name, { answers: answers.length, five: five.all[lang].length / 5, hunt: hunt.length, good: good.length });
  }
  const pair = (o) => `{\n  en: "${o.en}",\n  es: "${o.es}",\n}`;
  writeFileSync(join(OUT, "five.ts"), `// Made by scripts/words.mjs from the npm packages an-array-of-english-words 2.0.0, an-array-of-spanish-words 2.0.0
// and most-common-words-by-language 3.0.14 (all MIT). Words of five letters, one after another.
/** Common ones, to look for. Only ever add to the end. */
export const ANSWERS = ${pair(five.answers)};
/** All that count as a try, sorted. */
export const ALL = ${pair(five.all)};
`);
}
