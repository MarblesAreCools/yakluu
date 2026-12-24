// What there is to draw. Only ever add to the end of a list: a game says which word it means by its place.
const list = (words: string) => words.trim().split(/\s*,\s*/);

export const words: Record<"easy" | "hard", string[]> = {
  easy: list(`
    cat, dog, fish, bird, horse, cow, pig, sheep, duck, chicken, rabbit, mouse, snake, turtle, frog, bee, butterfly, spider, snail, ant,
    elephant, giraffe, lion, tiger, bear, monkey, penguin, whale, shark, octopus, crab, dolphin, owl, crocodile, camel, zebra, kangaroo, dinosaur, dragon, unicorn,
    sun, moon, star, cloud, rain, snowman, rainbow, lightning, tornado, fire, tree, flower, leaf, mushroom, cactus, palm tree, grass, mountain, volcano, island,
    beach, river, lake, waterfall, desert, forest, cave, bridge, road, house, castle, tent, igloo, barn, lighthouse, windmill, church, school, tower, door,
    window, chair, table, bed, sofa, lamp, candle, clock, watch, key, lock, mirror, bathtub, toilet, shower, toothbrush, soap, towel, pillow, blanket,
    cup, plate, fork, knife, spoon, bottle, jar, pan, teapot, fridge, oven, apple, banana, orange, pear, cherry, strawberry, grapes, pineapple, watermelon,
    lemon, carrot, tomato, potato, corn, onion, broccoli, pumpkin, egg, bread, cheese, pizza, hamburger, hot dog, ice cream, cake, cookie, donut, candy, popcorn,
    sandwich, soup, spaghetti, milk, coffee, car, bus, truck, bicycle, motorcycle, train, airplane, helicopter, boat, ship, rocket, submarine, tractor, ambulance, fire truck,
    wheel, traffic light, hot air balloon, parachute, skateboard, ball, balloon, kite, doll, teddy bear, robot, drum, guitar, piano, trumpet, violin, bell, microphone, camera, television,
    computer, phone, book, pencil, scissors, ruler, crayon, letter, envelope, hammer, saw, nail, screwdriver, ladder, bucket, broom, shovel, axe, rope, umbrella,
    hat, cap, shirt, pants, dress, skirt, sock, shoe, boot, glove, scarf, tie, belt, glasses, crown, ring, necklace, backpack, button, pajamas,
    eye, ear, nose, mouth, tooth, tongue, hand, foot, leg, arm, finger, hair, beard, heart, skull, baby, king, queen, pirate, witch,
    ghost, clown, princess, angel, mermaid, vampire, alien, astronaut, sword, treasure chest, map, flag, medal, present, snowflake, feather, bone, egg cup, nest, fence,
    swing, slide, football, basketball, soccer goal, fishing rod, anchor, magnet, light bulb, battery, dice, playing card, puzzle, ladybug, seahorse, starfish, hedgehog, squirrel, flamingo, swan`),
  hard: list(`
    birthday party, traffic jam, haircut, sunburn, nightmare, homework, picnic, wedding, sneeze, hiccups, jet lag, time travel, gravity, shadow, echo, reflection, magic trick, sleepwalking, stage fright, bad breath,
    bus stop, gas station, airport, train station, elevator, escalator, roller coaster, Ferris wheel, merry-go-round, haunted house, treehouse, sandcastle, greenhouse, aquarium, museum, library, movie theater, hospital, prison, supermarket,
    dentist, firefighter, plumber, waiter, hairdresser, photographer, detective, scientist, magician, lifeguard, beekeeper, lumberjack, referee, orchestra conductor, tightrope walker, ninja, cowboy, knight, mummy, werewolf,
    chess, bowling, archery, surfing, skiing, ice skating, rock climbing, scuba diving, weightlifting, boxing, yoga, tug of war, hide and seek, leapfrog, arm wrestling, tennis, golf, karate, marathon, high jump,
    vacuum cleaner, washing machine, dishwasher, microwave, toaster, blender, corkscrew, can opener, coat hanger, clothespin, ironing board, sewing machine, alarm clock, doorbell, mailbox, trash can, wheelbarrow, lawn mower, garden hose, watering can,
    solar system, black hole, satellite, telescope, microscope, comet, eclipse, flying saucer, space station, globe, compass, hourglass, sundial, thermometer, stethoscope, syringe, wheelchair, crutches, bandage, X-ray,
    earthquake, avalanche, tsunami, iceberg, oasis, coral reef, swamp, quicksand, tide, sunrise, fog, flood, drought, rainforest, campfire, fireworks, bonfire, geyser, glacier, canyon,
    family tree, treasure map, message in a bottle, love letter, piggy bank, lottery ticket, passport, diploma, newspaper, calendar, crossword, comic book, tattoo, mustache, mask, costume, shoelace, zipper, pocket, bow tie,
    chopsticks, sushi, taco, pancakes, popsicle, cotton candy, gingerbread man, fortune cookie, lemonade, smoothie, omelet, pretzel, garlic, chili pepper, peanut butter, honey, recipe, barbecue, leftovers, wedding cake,
    chameleon, peacock, platypus, sloth, porcupine, scorpion, jellyfish, hummingbird, woodpecker, caterpillar, spiderweb, anthill, beehive, doghouse, scarecrow, bird cage, fossil, pyramid, sphinx, totem pole,
    password, robbery, secret agent, boomerang, catapult, cannon, drawbridge, trampoline, seesaw, hammock, sleeping bag, parking meter, speed limit, flat tire, seat belt, bagpipes, accordion, harp, karaoke, selfie`),
};
