// Fixed catalog only. Never resolve a URL as a filesystem path.
pub fn get(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "acidrain_enabled.png" => include_bytes!("../../../web/world-icons/acidrain_enabled.png"),
        "alternatehunt.png" => include_bytes!("../../../web/world-icons/alternatehunt.png"),
        "angrybees.png" => include_bytes!("../../../web/world-icons/angrybees.png"),
        "antliontribute.png" => include_bytes!("../../../web/world-icons/antliontribute.png"),
        "atriumgate.png" => include_bytes!("../../../web/world-icons/atriumgate.png"),
        "autumn.png" => include_bytes!("../../../web/world-icons/autumn.png"),
        "balatro.png" => include_bytes!("../../../web/world-icons/balatro.png"),
        "banana.png" => include_bytes!("../../../web/world-icons/banana.png"),
        "bananabush_portalrate.png" => {
            include_bytes!("../../../web/world-icons/bananabush_portalrate.png")
        }
        "basicresource_regrowth.png" => {
            include_bytes!("../../../web/world-icons/basicresource_regrowth.png")
        }
        "bat_boss.png" => include_bytes!("../../../web/world-icons/bat_boss.png"),
        "bats.png" => include_bytes!("../../../web/world-icons/bats.png"),
        "bats_setting.png" => include_bytes!("../../../web/world-icons/bats_setting.png"),
        "bearger.png" => include_bytes!("../../../web/world-icons/bearger.png"),
        "beefalo.png" => include_bytes!("../../../web/world-icons/beefalo.png"),
        "beefaloheat.png" => include_bytes!("../../../web/world-icons/beefaloheat.png"),
        "beequeen.png" => include_bytes!("../../../web/world-icons/beequeen.png"),
        "bees.png" => include_bytes!("../../../web/world-icons/bees.png"),
        "bees_setting.png" => include_bytes!("../../../web/world-icons/bees_setting.png"),
        "berrybush.png" => include_bytes!("../../../web/world-icons/berrybush.png"),
        "birds.png" => include_bytes!("../../../web/world-icons/birds.png"),
        "boons.png" => include_bytes!("../../../web/world-icons/boons.png"),
        "branching.png" => include_bytes!("../../../web/world-icons/branching.png"),
        "brightmarecreatures.png" => {
            include_bytes!("../../../web/world-icons/brightmarecreatures.png")
        }
        "bunnymen.png" => include_bytes!("../../../web/world-icons/bunnymen.png"),
        "bunnymen_setting.png" => include_bytes!("../../../web/world-icons/bunnymen_setting.png"),
        "butterfly.png" => include_bytes!("../../../web/world-icons/butterfly.png"),
        "buzzard.png" => include_bytes!("../../../web/world-icons/buzzard.png"),
        "cactus.png" => include_bytes!("../../../web/world-icons/cactus.png"),
        "cactus_regrowth.png" => include_bytes!("../../../web/world-icons/cactus.png"),
        "carrot.png" => include_bytes!("../../../web/world-icons/carrot.png"),
        "carrots_regrowth.png" => include_bytes!("../../../web/world-icons/carrot.png"),
        "catcoon.png" => include_bytes!("../../../web/world-icons/catcoon.png"),
        "catcoons.png" => include_bytes!("../../../web/world-icons/catcoons.png"),
        "cave_ponds.png" => include_bytes!("../../../web/world-icons/cave_ponds.png"),
        "cave_spiders.png" => include_bytes!("../../../web/world-icons/cave_spiders.png"),
        "cavelight.png" => include_bytes!("../../../web/world-icons/cavelight.png"),
        "chess.png" => include_bytes!("../../../web/world-icons/chess.png"),
        "chest_mimics.png" => include_bytes!("../../../web/world-icons/chest_mimics.png"),
        "cookiecutters.png" => include_bytes!("../../../web/world-icons/cookiecutters.png"),
        "crabking.png" => include_bytes!("../../../web/world-icons/crabking.png"),
        "crow_carnival.png" => include_bytes!("../../../web/world-icons/crow_carnival.png"),
        "darkness.png" => include_bytes!("../../../web/world-icons/darkness.png"),
        "day.png" => include_bytes!("../../../web/world-icons/day.png"),
        "daywalker.png" => include_bytes!("../../../web/world-icons/daywalker.png"),
        "daywalker2.png" => include_bytes!("../../../web/world-icons/daywalker2.png"),
        "deciduousmonster.png" => include_bytes!("../../../web/world-icons/deciduousmonster.png"),
        "deciduoustree_regrowth.png" => {
            include_bytes!("../../../web/world-icons/deciduoustree_regrowth.png")
        }
        "deerclops.png" => include_bytes!("../../../web/world-icons/deerclops.png"),
        "dragonfly.png" => include_bytes!("../../../web/world-icons/dragonfly.png"),
        "dropeverythingondespawn.png" => {
            include_bytes!("../../../web/world-icons/dropeverythingondespawn.png")
        }
        "dustmoths.png" => include_bytes!("../../../web/world-icons/dustmoths.png"),
        "earthquakes.png" => include_bytes!("../../../web/world-icons/earthquakes.png"),
        "evergreen_regrowth.png" => {
            include_bytes!("../../../web/world-icons/evergreen_regrowth.png")
        }
        "extrastartingitems.png" => {
            include_bytes!("../../../web/world-icons/extrastartingitems.png")
        }
        "eyeofterror.png" => include_bytes!("../../../web/world-icons/eyeofterror.png"),
        "fern.png" => include_bytes!("../../../web/world-icons/fern.png"),
        "fishschools.png" => include_bytes!("../../../web/world-icons/fishschools.png"),
        "fissure.png" => include_bytes!("../../../web/world-icons/fissure.png"),
        "flint.png" => include_bytes!("../../../web/world-icons/flint.png"),
        "flower_cave.png" => include_bytes!("../../../web/world-icons/flower_cave.png"),
        "flower_cave_regrowth.png" => {
            include_bytes!("../../../web/world-icons/flower_cave_regrowth.png")
        }
        "flowers.png" => include_bytes!("../../../web/world-icons/flowers.png"),
        "flowers_regrowth.png" => include_bytes!("../../../web/world-icons/flowers.png"),
        "frograin.png" => include_bytes!("../../../web/world-icons/frograin.png"),
        "frogs.png" => include_bytes!("../../../web/world-icons/frogs.png"),
        "fruitfly.png" => include_bytes!("../../../web/world-icons/fruitfly.png"),
        "ghostenabled.png" => include_bytes!("../../../web/world-icons/ghostenabled.png"),
        "ghostsanitydrain.png" => include_bytes!("../../../web/world-icons/ghostsanitydrain.png"),
        "gnarwail.png" => include_bytes!("../../../web/world-icons/gnarwail.png"),
        "goosemoose.png" => include_bytes!("../../../web/world-icons/goosemoose.png"),
        "grass.png" => include_bytes!("../../../web/world-icons/grass.png"),
        "grassgekkos.png" => include_bytes!("../../../web/world-icons/grassgekkos.png"),
        "hallowed_nights.png" => include_bytes!("../../../web/world-icons/hallowed_nights.png"),
        "healthpenalty.png" => include_bytes!("../../../web/world-icons/healthpenalty.png"),
        "hound_mounds.png" => include_bytes!("../../../web/world-icons/hound_mounds.png"),
        "houndmound.png" => include_bytes!("../../../web/world-icons/houndmound.png"),
        "hounds.png" => include_bytes!("../../../web/world-icons/hounds.png"),
        "hunger.png" => include_bytes!("../../../web/world-icons/hunger.png"),
        "hunt.png" => include_bytes!("../../../web/world-icons/hunt.png"),
        "itemmimics.png" => include_bytes!("../../../web/world-icons/itemmimics.png"),
        "junkyard.png" => include_bytes!("../../../web/world-icons/junkyard.png"),
        "klaus.png" => include_bytes!("../../../web/world-icons/klaus.png"),
        "krampus.png" => include_bytes!("../../../web/world-icons/krampus.png"),
        "lessdamagetaken.png" => include_bytes!("../../../web/world-icons/lessdamagetaken.png"),
        "lichen.png" => include_bytes!("../../../web/world-icons/lichen.png"),
        "liefs.png" => include_bytes!("../../../web/world-icons/liefs.png"),
        "lightcrab_portalrate.png" => {
            include_bytes!("../../../web/world-icons/lightcrab_portalrate.png")
        }
        "lightflier_flower_regrowth.png" => {
            include_bytes!("../../../web/world-icons/lightflier_flower_regrowth.png")
        }
        "lightfliers.png" => include_bytes!("../../../web/world-icons/lightfliers.png"),
        "lightning.png" => include_bytes!("../../../web/world-icons/lightning.png"),
        "lightninggoat.png" => include_bytes!("../../../web/world-icons/lightninggoat.png"),
        "loop.png" => include_bytes!("../../../web/world-icons/loop.png"),
        "lunarhail_frequency.png" => {
            include_bytes!("../../../web/world-icons/lunarhail_frequency.png")
        }
        "lureplants.png" => include_bytes!("../../../web/world-icons/lureplants.png"),
        "malbatross.png" => include_bytes!("../../../web/world-icons/malbatross.png"),
        "marshbush.png" => include_bytes!("../../../web/world-icons/marshbush.png"),
        "merm.png" => include_bytes!("../../../web/world-icons/merm.png"),
        "merms.png" => include_bytes!("../../../web/world-icons/merms.png"),
        "meteorshowers.png" => include_bytes!("../../../web/world-icons/meteorshowers.png"),
        "meteorspawner.png" => include_bytes!("../../../web/world-icons/meteorspawner.png"),
        "molebats.png" => include_bytes!("../../../web/world-icons/molebats.png"),
        "moles.png" => include_bytes!("../../../web/world-icons/moles.png"),
        "moles_setting.png" => include_bytes!("../../../web/world-icons/moles_setting.png"),
        "monkey.png" => include_bytes!("../../../web/world-icons/monkey.png"),
        "monkey_setting.png" => include_bytes!("../../../web/world-icons/monkey_setting.png"),
        "monkeytail_portalrate.png" => {
            include_bytes!("../../../web/world-icons/monkeytail_portalrate.png")
        }
        "moon_berrybush.png" => include_bytes!("../../../web/world-icons/moon_berrybush.png"),
        "moon_bullkelp.png" => include_bytes!("../../../web/world-icons/moon_bullkelp.png"),
        "moon_carrot.png" => include_bytes!("../../../web/world-icons/moon_carrot.png"),
        "moon_fissure.png" => include_bytes!("../../../web/world-icons/moon_fissure.png"),
        "moon_fruitdragon.png" => include_bytes!("../../../web/world-icons/moon_fruitdragon.png"),
        "moon_hotspring.png" => include_bytes!("../../../web/world-icons/moon_hotspring.png"),
        "moon_rock.png" => include_bytes!("../../../web/world-icons/moon_rock.png"),
        "moon_sapling.png" => include_bytes!("../../../web/world-icons/moon_sapling.png"),
        "moon_spider.png" => include_bytes!("../../../web/world-icons/moon_spider.png"),
        "moon_spiders.png" => include_bytes!("../../../web/world-icons/moon_spiders.png"),
        "moon_starfish.png" => include_bytes!("../../../web/world-icons/moon_starfish.png"),
        "moon_tree.png" => include_bytes!("../../../web/world-icons/moon_tree.png"),
        "moon_tree_regrowth.png" => {
            include_bytes!("../../../web/world-icons/moon_tree_regrowth.png")
        }
        "mosquitos.png" => include_bytes!("../../../web/world-icons/mosquitos.png"),
        "mushgnome.png" => include_bytes!("../../../web/world-icons/mushgnome.png"),
        "mushroom.png" => include_bytes!("../../../web/world-icons/mushroom.png"),
        "mushtree.png" => include_bytes!("../../../web/world-icons/mushtree.png"),
        "mushtree_moon_regrowth.png" => {
            include_bytes!("../../../web/world-icons/mushtree_moon_regrowth.png")
        }
        "mushtree_regrowth.png" => include_bytes!("../../../web/world-icons/mushtree_regrowth.png"),
        "mutated_bearger.png" => include_bytes!("../../../web/world-icons/mutated_bearger.png"),
        "mutated_bird_gestalt.png" => {
            include_bytes!("../../../web/world-icons/mutated_bird_gestalt.png")
        }
        "mutated_birds.png" => include_bytes!("../../../web/world-icons/mutated_birds.png"),
        "mutated_buzzard_gestalt.png" => {
            include_bytes!("../../../web/world-icons/mutated_buzzard_gestalt.png")
        }
        "mutated_deerclops.png" => include_bytes!("../../../web/world-icons/mutated_deerclops.png"),
        "mutated_hounds.png" => include_bytes!("../../../web/world-icons/mutated_hounds.png"),
        "mutated_merm.png" => include_bytes!("../../../web/world-icons/mutated_merm.png"),
        "mutated_spiderqueen.png" => {
            include_bytes!("../../../web/world-icons/mutated_spiderqueen.png")
        }
        "mutated_warg.png" => include_bytes!("../../../web/world-icons/mutated_warg.png"),
        "nightmarecreatures.png" => {
            include_bytes!("../../../web/world-icons/nightmarecreatures.png")
        }
        "ocean_bullkelp.png" => include_bytes!("../../../web/world-icons/ocean_bullkelp.png"),
        "ocean_otterdens.png" => include_bytes!("../../../web/world-icons/ocean_otterdens.png"),
        "ocean_seastack.png" => include_bytes!("../../../web/world-icons/ocean_seastack.png"),
        "ocean_shoal.png" => include_bytes!("../../../web/world-icons/ocean_shoal.png"),
        "ocean_waterplant.png" => include_bytes!("../../../web/world-icons/ocean_waterplant.png"),
        "ocean_wobsterden.png" => include_bytes!("../../../web/world-icons/ocean_wobsterden.png"),
        "otters_setting.png" => include_bytes!("../../../web/world-icons/otters_setting.png"),
        "palmcone_seed_portalrate.png" => {
            include_bytes!("../../../web/world-icons/palmcone_seed_portalrate.png")
        }
        "palmconetree.png" => include_bytes!("../../../web/world-icons/palmconetree.png"),
        "palmconetree_regrowth.png" => {
            include_bytes!("../../../web/world-icons/palmconetree_regrowth.png")
        }
        "penguins.png" => include_bytes!("../../../web/world-icons/penguins.png"),
        "penguins_moon.png" => include_bytes!("../../../web/world-icons/penguins_moon.png"),
        "perd.png" => include_bytes!("../../../web/world-icons/perd.png"),
        "petrification.png" => include_bytes!("../../../web/world-icons/petrification.png"),
        "pigs.png" => include_bytes!("../../../web/world-icons/pigs.png"),
        "pigs_setting.png" => include_bytes!("../../../web/world-icons/pigs_setting.png"),
        "pirateraids.png" => include_bytes!("../../../web/world-icons/pirateraids.png"),
        "ponds.png" => include_bytes!("../../../web/world-icons/ponds.png"),
        "portal_spawnrate.png" => include_bytes!("../../../web/world-icons/portal_spawnrate.png"),
        "portalresurection.png" => include_bytes!("../../../web/world-icons/portalresurection.png"),
        "powder_monkey_portalrate.png" => {
            include_bytes!("../../../web/world-icons/powder_monkey_portalrate.png")
        }
        "prefabswaps_start.png" => include_bytes!("../../../web/world-icons/prefabswaps_start.png"),
        "rabbits.png" => include_bytes!("../../../web/world-icons/rabbits.png"),
        "rabbits_setting.png" => include_bytes!("../../../web/world-icons/rabbits_setting.png"),
        "reeds.png" => include_bytes!("../../../web/world-icons/reeds.png"),
        "reeds_regrowth.png" => include_bytes!("../../../web/world-icons/reeds_regrowth.png"),
        "regrowth.png" => include_bytes!("../../../web/world-icons/regrowth.png"),
        "resettime.png" => include_bytes!("../../../web/world-icons/resettime.png"),
        "rifts_enabled.png" => include_bytes!("../../../web/world-icons/rifts_enabled.png"),
        "rifts_enabled_cave.png" => {
            include_bytes!("../../../web/world-icons/rifts_enabled_cave.png")
        }
        "rifts_frequency.png" => include_bytes!("../../../web/world-icons/rifts_enabled.png"),
        "rifts_frequency_cave.png" => {
            include_bytes!("../../../web/world-icons/rifts_frequency_cave.png")
        }
        "roads.png" => include_bytes!("../../../web/world-icons/roads.png"),
        "rock.png" => include_bytes!("../../../web/world-icons/rock.png"),
        "rock_ice.png" => include_bytes!("../../../web/world-icons/rock_ice.png"),
        "rocky.png" => include_bytes!("../../../web/world-icons/rocky.png"),
        "rocky_boss.png" => include_bytes!("../../../web/world-icons/rocky_boss.png"),
        "rocky_setting.png" => include_bytes!("../../../web/world-icons/rocky_setting.png"),
        "saltstack_regrowth.png" => {
            include_bytes!("../../../web/world-icons/saltstack_regrowth.png")
        }
        "sapling.png" => include_bytes!("../../../web/world-icons/sapling.png"),
        "season_start.png" => include_bytes!("../../../web/world-icons/season_start.png"),
        "seasonalstartingitems.png" => {
            include_bytes!("../../../web/world-icons/seasonalstartingitems.png")
        }
        "shadowcreatures.png" => include_bytes!("../../../web/world-icons/shadowcreatures.png"),
        "sharkboi.png" => include_bytes!("../../../web/world-icons/sharkboi.png"),
        "sharks.png" => include_bytes!("../../../web/world-icons/sharks.png"),
        "slurper.png" => include_bytes!("../../../web/world-icons/slurper.png"),
        "slurtles.png" => include_bytes!("../../../web/world-icons/slurtles.png"),
        "slurtles_setting.png" => include_bytes!("../../../web/world-icons/slurtles_setting.png"),
        "snurtles.png" => include_bytes!("../../../web/world-icons/snurtles.png"),
        "spawnmode.png" => include_bytes!("../../../web/world-icons/spawnmode.png"),
        "spawnprotection.png" => include_bytes!("../../../web/world-icons/spawnprotection.png"),
        "specialevent.png" => include_bytes!("../../../web/world-icons/specialevent.png"),
        "spider_dropper.png" => include_bytes!("../../../web/world-icons/spider_dropper.png"),
        "spider_hider.png" => include_bytes!("../../../web/world-icons/spider_hider.png"),
        "spider_spitter.png" => include_bytes!("../../../web/world-icons/spider_spitter.png"),
        "spider_warriors.png" => include_bytes!("../../../web/world-icons/spider_warriors.png"),
        "spiderqueen.png" => include_bytes!("../../../web/world-icons/spiderqueen.png"),
        "spiders.png" => include_bytes!("../../../web/world-icons/spiders.png"),
        "spiders_setting.png" => include_bytes!("../../../web/world-icons/spiders_setting.png"),
        "spring.png" => include_bytes!("../../../web/world-icons/spring.png"),
        "squid.png" => include_bytes!("../../../web/world-icons/squid.png"),
        "stageplays.png" => include_bytes!("../../../web/world-icons/stageplays.png"),
        "start_location.png" => include_bytes!("../../../web/world-icons/start_location.png"),
        "summer.png" => include_bytes!("../../../web/world-icons/summer.png"),
        "summerhounds.png" => include_bytes!("../../../web/world-icons/summerhounds.png"),
        "tallbirds.png" => include_bytes!("../../../web/world-icons/tallbirds.png"),
        "task_set.png" => include_bytes!("../../../web/world-icons/task_set.png"),
        "temperaturedamage.png" => include_bytes!("../../../web/world-icons/temperaturedamage.png"),
        "tentacles.png" => include_bytes!("../../../web/world-icons/tentacles.png"),
        "terrariumchest.png" => include_bytes!("../../../web/world-icons/terrariumchest.png"),
        "toadstool.png" => include_bytes!("../../../web/world-icons/toadstool.png"),
        "touchstone.png" => include_bytes!("../../../web/world-icons/touchstone.png"),
        "tree_rock.png" => include_bytes!("../../../web/world-icons/tree_rock_regrowth.png"),
        "tree_rock_regrowth.png" => {
            include_bytes!("../../../web/world-icons/tree_rock_regrowth.png")
        }
        "trees.png" => include_bytes!("../../../web/world-icons/trees.png"),
        "tumbleweed.png" => include_bytes!("../../../web/world-icons/tumbleweed.png"),
        "twiggytrees_regrowth.png" => {
            include_bytes!("../../../web/world-icons/twiggytrees_regrowth.png")
        }
        "walrus.png" => include_bytes!("../../../web/world-icons/walrus.png"),
        "walrus_setting.png" => include_bytes!("../../../web/world-icons/walrus_setting.png"),
        "wanderingtrader_enabled.png" => {
            include_bytes!("../../../web/world-icons/wanderingtrader_enabled.png")
        }
        "wasps.png" => include_bytes!("../../../web/world-icons/wasps.png"),
        "weather.png" => include_bytes!("../../../web/world-icons/weather.png"),
        "wildfires.png" => include_bytes!("../../../web/world-icons/wildfires.png"),
        "winter.png" => include_bytes!("../../../web/world-icons/winter.png"),
        "winterhounds.png" => include_bytes!("../../../web/world-icons/winterhounds.png"),
        "winters_feast.png" => include_bytes!("../../../web/world-icons/winters_feast.png"),
        "wobsters.png" => include_bytes!("../../../web/world-icons/wobsters.png"),
        "world_size.png" => include_bytes!("../../../web/world-icons/world_size.png"),
        "wormattacks.png" => include_bytes!("../../../web/world-icons/wormattacks.png"),
        "wormattacks_boss.png" => include_bytes!("../../../web/world-icons/wormattacks_boss.png"),
        "wormlights.png" => include_bytes!("../../../web/world-icons/wormlights.png"),
        "worms.png" => include_bytes!("../../../web/world-icons/worms.png"),
        "year_of_the_beefalo.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_beefalo.png")
        }
        "year_of_the_bunnyman.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_bunnyman.png")
        }
        "year_of_the_carrat.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_carrat.png")
        }
        "year_of_the_catcoon.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_catcoon.png")
        }
        "year_of_the_dragonfly.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_dragonfly.png")
        }
        "year_of_the_gobbler.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_gobbler.png")
        }
        "year_of_the_knight.png" => {
            include_bytes!("../../../web/world-icons/year_of_the_knight.png")
        }
        "year_of_the_pig.png" => include_bytes!("../../../web/world-icons/year_of_the_pig.png"),
        "year_of_the_snake.png" => include_bytes!("../../../web/world-icons/year_of_the_snake.png"),
        "year_of_the_varg.png" => include_bytes!("../../../web/world-icons/year_of_the_varg.png"),
        _ => return None,
    })
}
