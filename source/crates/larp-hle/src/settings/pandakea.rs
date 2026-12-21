//! Pandakea is a second VISE application. It browses the editor's live
//! catalogue, and hands an intent to that editor. Only placement can charge.
use super::{BACK, CONFIRM, DOWN, LEFT, NEXT_PAGE, PREV_PAGE, RIGHT, UP, money, moved, shop};
use larp_gpu::phonescreen::{Page, Row, RowKind, Showroom};
use larp_i18n::{tr, tr_args};
use shop::furniture::{self, Product, Store};

#[derive(Default)]
pub(super) struct Browser {
    screen: Screen,
    aisle: usize,
    item: usize,
    button: usize,
    // Never use confirmation of an old offer to select another home or action.
    shown: Option<(Option<u32>, Product, usize)>,
}

#[derive(Default, PartialEq, Eq, Debug)]
enum Screen {
    #[default]
    Departments,
    Products,
    Detail,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Action {
    Stay,
    Close,
    Edit(u32),
    Preview(u32, u16, bool),
}

impl Action {
    pub(super) fn execute(self) -> bool {
        match self {
            Self::Stay => return false,
            Self::Close => {}
            Self::Edit(home) => furniture::request(home),
            Self::Preview(home, kind, extra) => {
                tracing::info!("Pandakea: preview {kind} at {home:x}, extra {extra}");
                furniture::request_product(home, kind, extra);
            }
        }
        true
    }
}

// A catalogue name and a line of copy, indexed by the permanent model id.
// Model names, prices, ownership and the department list stay in the editor.
const LABELS: &[(&str, &str)] = &[
    ("LÖAF", "Seats three. Sleeps one CEO."),
    ("ÖVERBORD", "The yacht is sold separately."),
    ("SITT", "One seat. Four dependable colleagues."),
    ("SPILL", "A landing pad for all six remotes."),
    ("SLIM", "Big plans. Very little hallway."),
    ("SQUARE", "A corner for each of your four guests."),
    ("BUDDY", "Keeps the snacks within reach."),
    ("GLOW", "Small glow. Full-size bedside table."),
    ("LÜMEN", "For a brighter reading of the fine print."),
    ("BINGE", "Screen and stand. Bring your own drama."),
    ("JÜNGLE", "A little privacy that grows on you."),
    ("SNEK", "All the stripes. None of the biting."),
    ("SNÖÖZ", "A big bed for bigger dreams."),
    ("DÜVET", "For two. Or one ambitious sleeper."),
    ("HÄNG", "A private office for your shirts."),
    ("STASH", "Because socks need a home too."),
    ("LANES", "Give your floor some direction."),
    ("RUND", "Ties the room together. No tools needed."),
    ("TÄN", "An out-of-office message with legs."),
    ("BÜBBLES", "A very small ocean with better service."),
    ("KLÜBB", "Your membership includes both arms."),
    ("WEÄV", "A basket with a better social life."),
    ("SLÄTT", "A little ventilation for long dinners."),
    ("STÄHL", "Cold seat. Brief meeting."),
    ("SWÄY", "Go places without leaving the porch."),
    ("HÏDE", "Gives every objection a little squeak."),
    ("RÄNK", "A throne for the bottom of the board."),
    ("TÄBB", "Front row at the coffee table."),
    ("KÜDDL", "Mind the gap. There isn't one."),
    ("SÜNK", "Keys go in. Decades pass."),
    ("MÖDE", "Straight lines. Crooked landlords."),
    ("CHÄPTR", "Just one more page until sunrise."),
    ("TÖES", "Give your feet a corner office."),
    ("LÄCE", "A rest stop between shoes."),
    ("PLÄNK", "Close enough to share a sandwich."),
    ("FLÄTT", "The guest list just got longer."),
    ("SUPPÄ", "Home of the emergency extra plate."),
    ("FÖLK", "Room for two coffees and one opinion."),
    ("LÖUIS", "Built for a palace. Holds your keys."),
    ("SÏP", "One tiny coffee. A three-hour lease."),
    ("FLÖR", "Even the legs dressed for dinner."),
    ("GLÄSS", "Fingerprints complete the finish."),
    ("PÏNT", "A whole table for one mug."),
    ("DÜCK", "Excellent altitude for a pizza box."),
    ("DRÄFT", "The first sentence is still up to you."),
    ("KLÄNG", "Every dropped pen gets an encore."),
    ("PÄPER", "For deals that could've been a text."),
    ("SHÏFT", "Your longest commute is to the fridge."),
    ("BÖSS", "A promotion for your lower back."),
    ("ÄRCHIV", "Take the office supply budget for a spin."),
    ("FÏLE", "Receipts go under R. Regrets too."),
    ("TÖSS", "Makes paperwork a three-point sport."),
    ("SPÏNE", "Your reading list goes vertical."),
    ("BÖXX", "One little apartment per obsession."),
    ("PÄNDA", "Our CEO tried to eat the shelves."),
    ("STÄCK", "Finally, a shelf for the spare bolts."),
    ("RÄKK", "A home for the box of other boxes."),
    ("ÖAK", "Give the family albums some roots."),
    ("NÏP", "A board meeting for bottles."),
    ("PRÏZE", "Make a museum out of one good thing."),
    ("SÖLÖ", "One twin per bed. Read the label."),
    ("LÖWW", "Roll out of bed. You're nearly there."),
    ("KRÖNA", "Take the royal side. Or both."),
    ("GÜEST", "Hospitality with a checkout date."),
    ("HÜSH", "Small tenant. Very demanding hours."),
    ("DRÄWR", "Socks upstairs. Secrets downstairs."),
    ("GLÄM", "The board has approved your face."),
    ("HÖÖK", "A tree that grows jackets."),
    ("CHÏLL", "Where leftovers serve a second term."),
    ("CÜBE", "A short walk from bed to cold pizza."),
    ("FRÖST", "Deep storage for impulse ice cream."),
    ("SÏMMR", "One pot away from a cooking show."),
    ("CÖIL", "A fine stage for your favorite pan."),
    ("BÏP", "Dinner is three loud beeps away."),
    ("KRÜST", "A two-car garage for bread."),
    ("BRÜ", "The only one here before the boss."),
    ("TÜMBL", "Two socks enter. One gets promoted."),
    ("SPÏNN", "A little agitation builds character."),
    ("SCRÄP", "A penthouse for potato peels."),
    ("ÄGÄIN", "Empty cans deserve a second career."),
    ("DÜST", "An old rival of the family dog."),
    ("SKYHÖG", "High-rise housing for a breeze."),
    ("FÄNN", "Puts a breeze on a pedestal."),
    ("GÜST", "A tailwind for your ankles."),
    ("BÄSS", "Share your taste through the walls."),
    ("DÖKK", "A tiny harbor for loud opinions."),
    ("GRÖÖV", "One good turn deserves another side."),
    ("PÄIR", "Left and right finally agree."),
    ("VÖLT", "Your garage band has a headquarters."),
    ("CÖIN", "Your bad taste costs a quarter."),
    ("TÖKEN", "Three initials. A lifetime of glory."),
    ("PÖNG", "Settle family business over the net."),
    ("SEÄR", "The chairman prefers his medium rare."),
    ("SMÖK", "A six-hour excuse to stay outside."),
    ("PÄRK", "Front row for the neighborhood drama."),
    ("PÏKNIK", "The ants have a standing reservation."),
    ("RÄTTAN", "A woven landing strip for iced tea."),
    ("TRÄIL", "Claim your spot beside the cooler."),
    ("FLÄM", "Vice City landscaping on one leg."),
    ("SPLÄSH", "A private waterfall for the pigeons."),
    ("FÖLD", "Origami with an electric bill."),
    ("ÖRB", "A small moon on the payroll."),
    ("TWÏNK", "For checking the bill after dark."),
    ("GLÏNT", "Flowers deserve a window seat."),
    ("REËD", "A skinny high-rise for cut stems."),
    ("LÏT", "Looks like you finished them all."),
    ("FRÜT", "Bananas get the best seat in the house."),
    ("BLÖÖM", "An apology in full color."),
    ("THÜMP", "Your downstairs neighbor knows the solo."),
    ("SPÏNNR", "One hand up. The other skips requests."),
    ("BÜKK", "Bring home dinner in pixels."),
    ("HÖPP", "King me. It's a management decision."),
    ("BÖNGO", "One drum away from a very long line."),
    ("HÏSKÖR", "The smallest arcade in the food court."),
    ("RÖÄR", "The back row lives three blocks away."),
    ("CHÖMP", "The panda warranty excludes bite marks."),
    ("KNÜT", "Two seats woven into one commitment."),
    ("BËRTH", "Drop anchor for six to eight hours."),
    ("DRÏFT", "Let the tide take your afternoon."),
    ("VÏSTA", "Best seat in the bay. Even inland."),
    ("DÖRR", "The velvet rope starts at your knees."),
    ("QUÄD", "Seats four. Two get an armrest."),
    ("DÜSK", "The sun sets before you get up."),
    ("FRÖND", "Our first palm to grow a light bulb."),
    ("BËÄKON", "Guide late arrivals to the sofa."),
    ("ÜPLÏFT", "For ceilings that crave the spotlight."),
    ("BLÖBB", "Our slowest employee of the month."),
    ("LÖÄN", "Interest builds after dark."),
    ("PÏNCH", "Please stop seasoning the lamp."),
    ("BLOKK", "Six sides to every bright idea."),
    ("AFTËR", "Deck today. Desk tomorrow."),
    ("SÏZZL", "In July it leaves a lasting impression."),
    ("CLÏNK", "Your ice gets a percussion section."),
    ("PÏPP", "The apple never falls far from lunch."),
    ("KÄSK", "Your drinks have come full circle."),
    ("PÄUS", "An excellent spot to avoid the weeding."),
    ("STRÖLL", "Watch the world do its steps."),
    ("KÄNVÄS", "The one canvas you're allowed to sit on."),
    ("BÄNK", "Pass the gravy downstream."),
    ("ZËST", "Room for a twist and a bad idea."),
    ("LÄND", "Drop your keys before they go missing."),
    ("TÖME", "Buy books faster than you read them."),
    ("BRÄGG", "Give your participation trophy a raise."),
    ("TÜKK", "Every drawer can be the junk drawer."),
    ("STÄLK", "Keep an eye on the panda in aisle six."),
    ("LÄSSA", "A brief stop for the second shoelace."),
    ("RÖOKIE", "Your first desk job is assembly."),
    ("DELGÄT", "Slide the hard work to the other side."),
    ("SKËTCH", "Where plans meet their first eraser."),
    ("RÖLL", "The trip to the printer counts as cardio."),
    ("QUÖRUM", "One less excuse to cancel the meeting."),
    ("ËLBÖW", "An extra joint for working late."),
    ("PËND", "Where deadlines go to retire."),
    ("GÜLP", "Where rumors go to cool off."),
    ("ÏVÖRY", "Every dinner party ends in a request."),
    ("DÜËT", "The best seat for missing a note."),
    ("KËYS", "Entire band seeks one spare outlet."),
    ("STÄND", "Your acceptance speech starts here."),
    ("ËKHO", "Every seat is now the front row."),
    ("RÏFF", "Carry a tune without learning one."),
    ("BÖÖM", "The party follows you home."),
    ("FÄDER", "Turn the singer down diplomatically."),
    ("KÜË", "The only meeting that starts on a break."),
    ("RËTRY", "Your childhood still wants a rematch."),
    ("PLÜG", "One more level. Suddenly it's breakfast."),
    ("THÜMB", "The official cause of every loss."),
    ("RÖÖK", "Take a castle before lunch."),
    ("PLÖT", "Everybody at this table is in on it."),
    ("FLÏKK", "Turn a blank wall into a sold-out show."),
    ("DÏÄL", "The forecast comes with a volume knob."),
    ("WÜFF", "He'll still take your side of the bed."),
    ("NÄPP", "For pets with a full day of nothing."),
    ("CHÖW", "Room service at ankle height."),
    ("TWËET", "A private balcony for a tiny tenor."),
    ("WHÏSTL", "The loudest way to ask for tea."),
    ("FÖÄM", "Write your own name wrong for free."),
    ("WHÏRR", "The fruit gets a very short workout."),
    ("PRËSS", "A hot deal between two slices."),
    ("BRÏSK", "The roast gets its own weather system."),
    ("BRËWS", "Cut the commute from couch to cold one."),
    ("SHELFÄ", "Every lid has a mate. Somewhere."),
    ("TÄDÄ", "A grand reveal even for leftovers."),
    ("STRÜNG", "Give your dryer the day off."),
    ("TRÜNDL", "Your socks get a ride to the cleaners."),
    ("HÄMPR", "One more shirt and it counts as a hill."),
    ("PEËK", "The sock drawer is now a walk-up."),
    ("SLÜRP", "Spilled the sawdust and the soda? Good."),
    ("BRRÏS", "Take a cold front from room to room."),
    ("BLÜST", "The fastest way to sort loose papers."),
    ("SÄW", "Measure twice. Buy more wood anyway."),
    ("MËTÄL", "For jobs too heavy for the kitchen table."),
    ("SPÄNN", "There's a place for that missing wrench."),
    ("LÄTCH", "The family jewels have socket sizes."),
    ("TRÖLLY", "Bring the whole garage to one bolt."),
    ("GRÏND", "Tool sharpening. Arguments cost extra."),
    ("BÖRE", "The board has approved another hole."),
    ("TÖTE", "A lunch box for people who eat bolts."),
    ("NÏKKEL", "Your song is next. It always is."),
    ("BÖW", "Leans in to see what you're reading."),
    ("BÖWL", "He swears it's been empty for hours."),
    ("GNÄW", "A stunt double for your good shoes."),
    ("PÖÜNCE", "Schedule the hunt for 3 a.m."),
    ("WÏKKR", "A basket for your other good intentions."),
    ("ËMBER", "Your stories get better after dark."),
    ("CHÄRR", "PandaMart calls that a grill mark."),
    ("RÏNSE", "Leave the barbecue sauce outside."),
    ("SHÄDE", "Reserve a patch of night at noon."),
    ("WÄDE", "The local pigeons demand a spa."),
    ("GNÖM", "Unpaid security. Hat included."),
    ("WHËËL", "One wheel. Two hands. All your dirt."),
    ("MÏST", "Give the breeze a water budget."),
    ("CÖVE", "Make room for the catch of the day."),
    ("PLÄCE", "Claim your seat before the gulls do."),
    ("PÄLMA", "The tropics are passing the potatoes."),
    ("KRÜLL", "More carving than the holiday roast."),
    ("LÏNJE", "Clean lines until dinner arrives."),
    ("ÄNGLE", "A very sharp answer to where to sit."),
    ("TÄLL", "See eye to eye with the bartender."),
    ("HÏNGE", "The spare dining room folds away."),
    ("RËGÄL", "Sleep like the crown owes you money."),
    ("VÏSIT", "Just enough bed for a short stay."),
    ("RÖYÄL", "Your in-laws just extended their stay."),
    ("RËÄCH", "Everything you need at 2 a.m."),
    ("ÜNPÄK", "The suitcase can take the week off."),
    ("PRÏMP", "Board meeting in five. Almost human."),
    ("PÖSE", "Front row for your morning debut."),
    ("RÏSE", "A small machine with terrible timing."),
    ("LÄPP", "Take the office to the couch."),
    ("TÖRN", "Your desk doubles as a space heater."),
    ("PÏXEL", "Your spreadsheets get a wider audience."),
    ("JÄMM", "Out of cyan. Even for black and white."),
    ("RÏNG", "For the lost art of hanging up loudly."),
    ("ÄTLAS", "Spin the world on your lunch break."),
    ("KNOTT", "Learn to sail without getting up."),
    ("SKÏM", "Look cultured one cover at a time."),
    ("ËLL", "Two naps meet at a right angle."),
    ("MÖÖR", "Permission to snuggle ashore."),
    ("MÜSE", "Take a seat and become part of the show."),
    ("KRËÄK", "Every good porch story needs a sound cue."),
    ("CÖÄST", "Give your morning mug a waterfront lot."),
    ("LÖFT", "High ceilings. Low coffee."),
    ("DÖTT", "A tiny stage for one expensive candle."),
    ("TÏKK", "Grandpa still runs the house on time."),
    ("ÄRT", "Nobody knows. The plaque costs extra."),
    ("GLÄZE", "Flowers optional. Pedestal encouraged."),
    ("RÖMA", "All roads lead to the mantel."),
    ("BÜDD", "Single stem seeks long-term arrangement."),
    ("WÏCK", "A porch light with a bedtime."),
    ("CHÏRP", "Great plumage. No early morning solos."),
    ("PRÏNT", "Flip through a gallery in your slippers."),
    ("BÄRK", "The only mortgage paid in biscuits."),
    ("BRÏS", "Generates enough power to impress a gnome."),
    ("SVÄMP", "Our lawyers say to admire it from afar."),
    ("HÄST", "Our first seahorse with a lawn permit."),
    ("SÖAK", "Book a long weekend in your bathroom."),
    ("DRÖPP", "For rehearsing arguments you already lost."),
    ("THRÖN", "Executive seating. Door locks advised."),
    ("SLÄTS", "Arrives rolled. Stays rolled."),
    ("WÄGH", "Our returns desk knows this one."),
    ("SKÅL", "Spin to find your time zone for drinks."),
    ("TÏPSY", "Room service has your home address."),
    ("KÖRK", "Start a cellar on the seventh floor."),
    ("TÄPP", "The neighborhood heard you got one."),
    ("DÄUB", "Still life. Still no offers."),
    ("FLÄSH", "A better angle for your dating profile."),
    ("NÖTAR", "Keeps the score when the band forgets."),
    ("DRÄPA", "Tonight's outfit is holding auditions."),
    ("STRÜM", "Guitar included. Talent sold separately."),
    ("KÄBEL", "Put the band on a rolling budget."),
    ("PËDAL", "A scenic ride past the same outlet."),
    ("SQUÄT", "At last a cage for your ambition."),
    ("FLÏPP", "The only spare you want around the waist."),
    ("ZËNN", "Lie down and call it a practice."),
    ("KÖMBI", "Your socks have requested privacy."),
    ("PÜFF", "Sink in. Send for help."),
    ("FLÄTA", "We wove our way out of a tight corner."),
    ("FÖRR", "Back by your grandmother's demand."),
    ("SNÏPP", "For the friend who cuts their own bangs."),
    ("HÄVN", "Seats two or one very long dog."),
    ("RÄD", "A front row seat to family drama."),
    ("GÄLLER", "Your clutter can finally breathe."),
    ("LÏNN", "A truce between fitted sheets."),
    ("GÖMMA", "Shut the doors. Cleaning complete."),
    ("RÜLLA", "Take the mess to another room."),
    ("BLÄDD", "Last year's news within arm's reach."),
    ("LÅDA", "For cables to things you used to own."),
    ("VÄRME", "For both nights of winter."),
    ("DÖSA", "Reserve with a towel before sunrise."),
    ("ÏSKA", "A cold seat when the chairs run out."),
    ("LYKTA", "A runway for moths."),
    ("GRÖDD", "Your seedlings are moving up."),
    ("DÜGG", "A water park on a lawn budget."),
    ("SPËTS", "A pointy hint to give you some space."),
    ("SÖMN", "Named after its watering schedule."),
    ("HÖGHET", "The lobby called. It wants this back."),
    ("PËNGAR", "We already collected the first dividend."),
    ("HÅLIG", "Designer holes at regular leaf prices."),
    ("GÅNG", "An aisle for your midnight snack run."),
    ("VÄVD", "Take your shoes off before the tour."),
    ("RÖSA", "Wipe both feet. The bird only wipes one."),
    ("FJÄDER", "Make an entrance before you even knock."),
    ("SËNT", "Late checkout is finally up to you."),
    ("RÜM", "Decor only. The hotel kept the key."),
    ("MÄRMOR", "Heavy enough to stay with the room."),
    ("SVÏT", "Check your bags in for a longer stay."),
    ("LÄSA", "One more chapter. Famous last words."),
    ("VÏLA", "The official home of yesterday's shirt."),
    ("SÖDER", "Front row for the neighbor's barbecue."),
    ("STÜBB", "Ask about our branch locations."),
    ("KÖL", "That crunch was probably sand."),
    ("LËJON", "Buy two. The gate looks lonely."),
    ("SJÖFRU", "Moved inland for the school district."),
    ("KLÖT", "A crystal ball for your next lawn bill."),
    ("BÖLL", "A tiny room with a one-person lease."),
    ("TRÅD", "Your bookmark can see the floor."),
    ("SKËN", "Bring the nightclub to book club."),
    ("SLÖJD", "For first editions and second thoughts."),
    ("TÄLA", "Some chapters deserve an audience."),
    ("SKÄRM", "The shortest route to a spare room."),
    ("DÖCKA", "Finally someone else can wear that coat."),
    ("GLÄNS", "Catch that last stray eyebrow."),
    ("LÖCK", "The curls have their own valet."),
    ("VILOSTÜND", "Leave your shoulders at reception."),
    ("BÖRD", "Breakfast served whenever you get up."),
    ("VÄRD", "Tell your in-laws the wait is two hours."),
    ("STRÜT", "Because a pint is a single serving."),
    ("MYNT", "The chips are stuck in row B again."),
    ("BRÏCKA", "Room service can take the night off."),
    ("DÏSK", "A very expensive home for dirty plates."),
    ("SKÅP", "For all six bags of emergency pasta."),
    ("ÄPPLET", "Display your bananas while they last."),
    ("LÄGER", "Give the big mixer a permanent address."),
    ("GÄMMAL", "Your potatoes deserve an heirloom."),
    ("TVÄTT", "Mud gets its own bathroom."),
    ("SKÖN", "A lace break before the morning rush."),
    ("DÄMMIG", "Housekeeping has a company car."),
    ("RËSA", "Keep the weekend packed by the door."),
    ("HËM", "Leave the street where it belongs."),
    ("FRËDLIG", "Negotiates peace with the curtains."),
    ("BLÄDMIX", "For rooms afraid of a little color."),
    ("ÖRMBUNKE", "A soft landing for stray dust."),
    ("SPËTSIG", "All the drama of a very good haircut."),
    ("ÖRAT", "Great listener. Terrible advice."),
    ("FLÄCKIG", "Every leaf has its own dress code."),
    ("PËNSEL", "Finally a table you can ruin on purpose."),
    ("FÄRGVAGN", "The entire rainbow on wheels."),
    ("SKÏSSA", "A front-row seat to a blank canvas."),
    ("LJÜSRÖR", "For the part of the night called dawn."),
    ("TVÅSAM", "A seat for you and your plus one."),
    ("SPÅRET", "Alphabetical until the next party."),
    ("BLÅSSET", "Even a soloist needs some support."),
    ("OMTAG", "Set down your drink for the encore."),
    ("SKÏVBORD", "Your record collection has a landlord."),
    ("KÜBLJUS", "The only square invited to jazz night."),
    ("BËTRAKTA", "Rest your feet and judge the art."),
    ("UTSTÄLL", "Give your weirdest purchase a promotion."),
    ("ÄRVGODS", "Includes a vague story about your aunt."),
    ("BRËVFACK", "Your bills now have assigned seating."),
    ("BËSÖK", "Just comfy enough for a short visit."),
    ("DÜBBEL", "For when one mistake is never enough."),
    ("TÜGGARE", "The audit committee hates this one."),
    ("ÅRSBÖX", "Ten years of receipts and one pen."),
    ("BRÄDSÄTE", "Watch the waves without getting up."),
    ("NÄPPET", "Every weekend neatly lined up."),
    ("KROKBOX", "Tiny luggage for a very big fish."),
    ("FÅNGST", "All tangled up since the last trip."),
    ("BRYGGAN", "Keep the wet stuff out of the car."),
    ("SÄNDKORN", "Bring half the beach home with you."),
    ("VERKSTÄD", "A pit stop for your coffee."),
    ("LYSKÄGLA", "Find the bolt you dropped last year."),
    ("LYFTEN", "A low profile in a high-rent district."),
    ("TRYCKLUFT", "An impressive collection of air."),
    ("RESËRV", "Some assembly still on the shelf."),
    ("KLÏPPET", "Just a trim. Famous last words."),
    ("LÜVA", "Space travel for the freshly permed."),
    ("RÜLLFACK", "Your bobby pins are moving out."),
    ("MÄSSING", "An open invitation to overdress."),
    ("VÄNTRUM", "She said five more minutes in 1998."),
    ("BLÄCKET", "Think twice about the matching ones."),
    ("KLÖTSAR", "Building permits sold separately."),
    ("PLÄSTIG", "Somebody saved you a seat at snack time."),
    ("TÜGGUMMI", "One quarter closer to the dentist."),
    ("SNÜRRA", "A helipad under every couch."),
    ("KÜDDIG", "For meetings held at carpet level."),
    ("MÏNITÖRST", "The water alone is fourteen dollars."),
    ("BÄRHJÄLP", "Five stars for carrying your baggage."),
    ("INCHËCK", "A warm welcome at all hours."),
    ("VÄLKOM", "The first stop for room keys."),
    ("PLÄTSEN", "Late checkout starts right here."),
    ("KÄPTEN", "The sea legs go under the table."),
    ("VÏLOSTOL", "A full day of doing very little."),
    ("FLÄKTEN", "At last you have a fan."),
    ("SKÜMNING", "Find your sandals after sunset."),
    ("ÖVAKT", "Knows who took the last pineapple."),
    ("GRÖNBÄNK", "Finally a good place to make a mess."),
    ("DROPPAR", "Room service for the thirsty ones."),
    ("SÖLSIKKA", "Follows the sun for a living."),
    ("RÜNDBUSK", "A hedge with a salon membership."),
    ("KRÜPET", "The only bug we ship on purpose."),
    ("SLÄNGEN", "Give that green spaghetti a home."),
    ("FÄLGEN", "Four walls deserve a fifth wheel."),
    ("BJÖRNEN", "Mostly stuffing. Entirely in charge."),
    ("SÖNDAG", "Two shelves for last night's dishes."),
    ("VÅFFLAN", "Tiny parking spots for syrup."),
    ("BÖNKROSS", "Your downstairs alarm clock."),
    ("MÖKKA", "Small pot. Big plans for the morning."),
    ("FRÜKTPRESS", "Make the oranges talk."),
    ("BRÖDBOX", "Safe house for a wanted loaf."),
    ("TRËSITS", "Seats three or one with a blanket."),
    ("SMÜLOR", "Keep the popcorn within arm's reach."),
    ("SPÖLA", "Please rewind. We know where you live."),
    ("BÄSKNAPP", "Let the whole block hear the trailer."),
    ("MJÜKLAND", "A soft landing for the remote."),
    ("ANÄNAS", "Tropical lighting for a rainy sequel."),
    ("SYBÖRD", "Every great disguise starts here."),
    ("SÖMMEN", "For sitting through a long stitch."),
    ("FÖRSTORA", "Even the fine print looks guilty."),
    ("NÄTKORG", "A little jail for runaway yarn."),
    ("LÖNNBAR", "Your new excuse to stay in."),
    ("SKÜMKRAN", "The head of our foam department."),
    ("RÜNDA", "The next round is on the table."),
    ("BAKRÜM", "Where the boss sits with the books."),
    ("FLÄSKRAD", "Line up the usual suspects."),
    ("CHËFEN", "Make big decisions in your slippers."),
    ("MÖTESBORD", "Seats everyone who could have emailed."),
    ("PÖSTFACK", "One slot for every final notice."),
    ("KLÖTTER", "Draw an arrow up. Meeting over."),
    ("SNÄBBTAL", "Tell the kitchen to hold your calls."),
    ("SEDLÄR", "Our CEO's favorite musical instrument."),
    ("SÄNDNING", "Local news starts in your spare room."),
    ("PRÄTSTOL", "Settle in for a very long story."),
    ("VÏSKA", "Give your inside voice a big break."),
    ("RÖRBILD", "A screen with a generous backside."),
    ("TÜRNEN", "Your gear flies first class."),
    ("BÄNKLAG", "Five seats for next year's starters."),
    ("BÖLLHUS", "A court order to tidy up."),
    ("HJÜLSTÖD", "Reserved parking for two wheels."),
    ("HÜVUDSAK", "Put your glory days on the shelf."),
    ("VÏNNARE", "First place in online shopping."),
    ("GYMFÏKA", "The real reason we joined the gym."),
    ("HÜSBÅT", "Give those deck shoes shore leave."),
    ("VEKÄ", "Old sailors called this a night light."),
    ("SMÅSKEPP", "All the joy of skipping marina fees."),
    ("SNÄCKSKÅL", "Your beach vacation in a bowl."),
    ("TRÄGAP", "Housebroken since the sawmill."),
    ("TYGFACK", "Every shelf is a project for later."),
    ("SKÄRGÅRD", "Stow the good china before high tide."),
    ("SÖMNIG", "Check out whenever you wake up."),
    ("KLÄDSKÅP", "A second bedroom for your coats."),
    ("NÄTTBORD", "Front row seat for your alarm clock."),
    ("KLÄDHÖG", "Seats one person or six outfits."),
    ("SÄNGMAT", "Get crumbs in bed like royalty."),
    ("BÄDHYLLA", "Give your fancy soap the top shelf."),
    ("TÅTÖRR", "A dry runway for ten little toes."),
    ("VÏKT", "Three towels too nice to use."),
    ("LÜGNET", "The board approves a long bath."),
    ("MÅLTÏD", "Leave a little room for gossip."),
    ("TËTVÅ", "A cozy corner for spilling the tea."),
    ("RÜLLTE", "Bring the whole menu to the sofa."),
    ("BLÄDTE", "One more cup before we get to work."),
    ("TÅRTFAT", "Give dessert the podium it deserves."),
    ("DÏSKEN", "Bring window shopping indoors."),
    ("GLÏMTA", "Let the small stones have their day."),
    ("HÄLSEN", "A model who works for necklaces."),
    ("TÏDSTÖD", "Even a watch needs time off."),
    ("FACKLÏT", "One drawer for every missing earring."),
    ("FËMMIN", "Five more minutes start here."),
    ("KÄNNAN", "Pours lemonade. Moonlights as a vase."),
    ("LYSSNÄ", "Two seats for the low notes."),
    ("GÄSTLISTA", "Your drink made the guest list."),
    ("SKÏVFACK", "Give every mixtape its own address."),
    ("KERÄMIK", "Slow jazz deserves soft lighting."),
    ("LÜDDIG", "Bare feet get backstage passes."),
    ("FLÄMHJÄRT", "A little romance for the windowsill."),
    ("ÖRKIDE", "Demands its own dressing room."),
    ("SPÏNDEL", "Eight legs would be an understatement."),
    ("GJÜTJÄRN", "Survives even our accounting office."),
    ("KRÖNBLAD", "A crown for the sunny corner."),
    ("ÅRETRÜNT", "Year-round foliage with benefits."),
    ("SNÏCKRA", "Make the next table yourself."),
    ("BÖCKEN", "A very steady pony for the shop."),
    ("SÅGBÖRD", "The start of a beautiful bookshelf."),
    ("SVÄNGEN", "Every corner has two sides."),
    ("GRÏPEN", "Holds a grudge and a two by four."),
    ("SLÄDDRULL", "The outlet is always one wall over."),
    ("SPÅBÖRD", "The future has a reservation for two."),
    ("KÖPLATS", "A seat while fate checks its calendar."),
    ("SKËNET", "Set the mood for a vague prediction."),
    ("FRÄMTID", "I see another purchase in your future."),
    ("KLÄNGSKÅL", "A little peace with a long echo."),
    ("PÅFÅGEL", "Still dressed for the grand opening."),
    ("INFLÜTT", "First sofa. Last moving favor."),
    ("LÄTTBORD", "Seats four for instant noodles."),
    ("BÖRJA", "The first closet you can carry solo."),
    ("RÖRLJUS", "A bright idea on a short budget."),
    ("GRÜSFRI", "Your landlord sends their thanks."),
    ("STÄDET", "Heavy enough to stay out of the mail."),
    ("BALÄNS", "Put a little order in your rotation."),
    ("GNÏSTOR", "Park the sparks somewhere tidy."),
    ("AXËL", "Everyone needs a little support."),
    ("DEPÅSTÖD", "Even dirt bikes take a seat."),
    ("LËRHATT", "Keep a souvenir from that last jump."),
    ("SNÏTTYTA", "Give your onions room to breathe."),
    ("SKÜLJA", "Every dinner party ends here."),
    ("STËKYTA", "Breakfast for six in one flip."),
    ("FRÏTÖS", "The fries have their own apartment."),
    ("HËTVATTEN", "Enough tea for the entire night shift."),
    ("DRÏPPA", "Let gravity finish the dishes."),
    ("RËTUR", "For the ball that got away."),
    ("RÜLLHJÄLP", "A little push toward greatness."),
    ("KÄGLAN", "Nine friends sold separately."),
    ("KÖRSTOL", "The best seat for armchair racing."),
    ("UTSÏKT", "Keep your best ideas in the top drawer."),
    ("BÜGGDEL", "Your collection has room to grow."),
    ("BÏLBLAD", "Thousands of miles between two covers."),
    ("MÏNIBIL", "Finally a car that fits in the house."),
    ("FÏLTEN", "Fold today. Hibernate tomorrow."),
    ("LJÜSKRONA", "Dinner just acquired a dress code."),
    ("PARÏSEN", "Fancy enough to charge a cover."),
    ("SLÄDDLÖS", "Takes a night off from the outlet."),
    ("SMÏNKLJUS", "Get ready for your close-up."),
    ("NYTTÖ", "Give the spare supplies a promotion."),
    ("HÖGRE", "Meet the back of the top shelf."),
    ("FLÄKVAGN", "For boxes that prefer a chauffeur."),
    ("SPÖLAUT", "For a driveway with a colorful past."),
    ("HÏNKEN", "Every spill deserves a getaway car."),
    ("BÄRKORG", "An entire errand in one trip."),
    ("LÏLLTRÄD", "A forest with a very short commute."),
    ("TÖRSTFRI", "Thrives on your busy schedule."),
    ("BLÄDVÄN", "A big green welcome for the windowsill."),
    ("PËRSILJA", "Your kitchen gets its first garden."),
    ("RÖSEN", "A dozen ways to say sorry."),
    ("BESKÄR", "Crop the mess out of your next call."),
    ("RÜLLSITS", "For the long night after a short shoot."),
    ("HÏTTAD", "A home for every missing lens cap."),
    ("BLÏXT", "Find out next week if you blinked."),
    ("STÜDS", "Sunshine on the other cheek."),
    ("PÜDRA", "A whole dressing room with a handle."),
    ("DRÄGET", "Room for six and a rules dispute."),
    ("FÖRST", "Pick a seat before someone calls it."),
    ("KÖMPIS", "It pays to know the banker."),
    ("VRÏDEN", "Left foot red. Right knee regrets."),
    ("SÖTSAK", "Bribes for whoever keeps score."),
    ("UPPLÜST", "See who hides a card up their sleeve."),
    ("RÏLLA", "Your music collection gets top billing."),
    ("LÜRSITS", "One track turns into both sides."),
    ("SKÏVLÅDA", "Three knobs. One noise complaint."),
    ("HÖGLJUD", "Introduce the neighbors to your taste."),
    ("BÄNDSPEL", "Rewind to the good part."),
    ("KÄKSTÅND", "Build your empire one muffin at a time."),
    ("KÄSSAN", "Keep the change. Count it first."),
    ("BÜLLFÖN", "Window shopping for the hungry."),
    ("BRÖDKORG", "A soft landing for a hard crust."),
    ("TÅRTLOCK", "Now the last slice has a roof."),
    ("PÅTÅR", "Serve the early shift twice."),
    ("LÄSRAD", "Now you can sort by spine color."),
    ("KAPÏTEL", "One more page. There goes Sunday."),
    ("BÖKSTÖD", "Hold my tea. The plot just thickened."),
    ("SÏDLJUS", "Read past bedtime on company time."),
    ("RÏTNING", "Tour mansions without the shoe covers."),
    ("KÖRTFIL", "Your contacts survived the outage."),
    ("DRÜVBORD", "Room for six self-appointed experts."),
    ("SÏPPSITS", "Take a seat before the second flight."),
    ("ÅRGÅNG", "The good labels get the front row."),
    ("FRÜKTVIN", "Finally a use for the fruit bowl."),
    ("MÏDDAG", "Make takeout look like an anniversary."),
    ("GLÄSBÄNK", "The best seat for a glass house."),
    ("ÖDLAN", "An entire climate on your sideboard."),
    ("ORMHÜS", "Several stories. No stairs required."),
    ("FÅGELBO", "An open floor plan with a low ceiling."),
    ("TÄSSLÅDA", "A studio flat for the family pet."),
    ("VÄNTSAL", "Your flight boards in another hour."),
    ("GÄTEBORD", "A layover for your airport coffee."),
    ("BLÄDDRA", "All the news from three months ago."),
    ("RÜLLGODS", "One trip from the car. Make it count."),
    ("PÄCKAD", "Leave room for the hotel slippers."),
    ("RESBÖK", "Plan the trip from the good couch."),
    ("ÖRONRO", "Your neighbors asked us to stock these."),
    ("KÄLLARSTÄLL", "Store your savings on their side."),
    ("SPËLHALL", "Enter your initials. We own them now."),
    ("MYNTSÏTS", "Save your seat with a single quarter."),
    ("LÄSKBANK", "Cold drinks. Even colder refund policy."),
    ("GÖDISVAL", "The blue ones cost an extra ticket."),
    ("VÏNSTSKÅP", "Point at the top shelf and dream."),
    ("KRAMPRÏS", "Yours for just four thousand tickets."),
    ("VÏLOLÄGE", "Your insurer approved half a nap."),
    ("RÖNDVAGN", "Take the paperwork on rounds."),
    ("KÖNUMMER", "Your appointment was two hours ago."),
    ("PÜLSBILD", "Watch your heart rate at checkout."),
    ("FÖRBAND", "Every bandage has a billing code."),
    ("VÅGRÄTT", "Take your shoes and wallet off first."),
    ("NÄTTPASS", "The day shift left you a sticky note."),
    ("ÖVERTÏD", "Your back just joined the union."),
    ("ARKÏVRAD", "File complaints in the bottom drawer."),
    ("FÄXPÅ", "Send a PDF the long way around."),
    ("HÄNGKVAR", "Leave a coat so you look busy."),
    ("NATTKÖPP", "We pay you. You pay us back in coins."),
    ("SÖLSOFFA", "The cat has reserved both cushions."),
    ("VÏLFLÄTA", "Listen to the neighbors in comfort."),
    ("LJUSBORD", "Warm pastries in the afternoon sun."),
    ("SKYMNING", "For when the sun clocks out."),
    ("KVÏTTER", "Our only bird with a snooze button."),
    ("SVALVÏND", "A seaside breeze on a city budget."),
    ("NÄTTHÖRN", "Put a glass of water within elbow range."),
    ("MÅNSKEN", "Read the fine print before bed."),
    ("SNÖSA", "Nine more minutes on the company dime."),
    ("KÜDDEN", "For the chair you keep clothes on."),
    ("KÖRGNATT", "Give the floor pile a proper address."),
    ("VÏLORÅD", "Step one was closing the shopping app."),
    ("SKRÏVVRÅ", "Room for one laptop and half a lunch."),
    ("PLÜGGSITS", "A front row seat to your own deadline."),
    ("LÄXLJUS", "Prove to the neighbors you study."),
    ("BREVRÅD", "Bills go here until payday."),
    ("KÜRSBOK", "One essay. Forty open tabs."),
    ("ÖMKAST", "For every draft before the good one."),
    ("PÏPVÅG", "One beep wakes the entire studio."),
    ("MÖRGONBRYG", "The only roommate up before you."),
    ("PRËSSA", "A little cardio before breakfast."),
    ("KÖPPTORN", "Six more reasons to skip the dishes."),
    ("SPÏLLRULL", "Be ready when the blender lid pops."),
    ("TÜBORD", "Fits two plates and one rent hike."),
    ("SÄLLSKAP", "Buy a second one if the date goes well."),
    ("BRÏCKAN", "Carry dinner the full six feet."),
    ("SKÅLPAR", "One for you. One for more pasta."),
    ("SMÄKSAK", "Keep the peace with two hot sauces."),
    ("LÅGPRÏS", "Dim enough to hide the takeout boxes."),
    ("BÏOBÄNK", "Hide the cables before company arrives."),
    ("KVÄLLSBÏLD", "Watch the ads that paid for this app."),
    ("RUMSBRÜM", "Your neighbors get the soundtrack free."),
    ("SKÏVKVÄLL", "Finally own a movie until it scratches."),
    ("OMTÏTT", "The director insisted on six endings."),
    ("FÖRSTÄPLATS", "No one can kick the back of your seat."),
    ("HÄCKBRÄD", "Keep knife marks off the rental."),
    ("BLÄDVAKT", "Fewer surprises in the kitchen drawer."),
    ("KRYDDÏG", "For the recipe you almost followed."),
    ("STËKPÄNN", "A second chance for leftover rice."),
    ("HÖGTRÄV", "Avoid the dishes for three more days."),
    ("SLEVHÜS", "Every spoon gets a window seat."),
    ("STRÜMPFACK", "One drawer for socks awaiting a match."),
    ("TVÄTTVÄNT", "A waiting room for your good jeans."),
    ("SÄSONGLÅD", "Keep your spare keys in the same place."),
    ("SKÖPAR", "Also a fine home for old receipts."),
    ("PLÄGGSÏTS", "Holds a week of almost clean clothes."),
    ("TAKTSÏTS", "Take a seat for your standing ovation."),
    ("STRÄNGVÄN", "Three chords and a place to start."),
    ("RÖSTFÅNG", "Catch every note and passing siren."),
    ("KLAVÏR", "Scales today. Sold-out shows tomorrow."),
    ("RESKOSTÜM", "Give that interview suit a vacation."),
    ("ELRÏFF", "Start a band before naming it."),
    ("TYSTÖRA", "A peace offering to the next unit."),
    ("HEMMÄKLACK", "Boo the ref from the comfort of home."),
    ("PÖKALBÄNK", "Make room for all those close calls."),
    ("FÖRSTASLAG", "Practice your swing outside please."),
    ("KÖRGKUNG", "The ball is still under contract."),
    ("SLÜTSPEL", "Ask us who signed it after checkout."),
    ("MÄSTARPRÏS", "Skip the season and buy the trophy."),
    ("TÖRKSÏTS", "A seat for the last sock to come off."),
    ("RÜLLMOLN", "Hotel treatment with your own laundry."),
    ("NÄSDÜK", "For the day your rent goes up."),
    ("TVÅLDRÖP", "Clean hands look good on the books."),
    ("GÄSTVÄRD", "Your guests packed chargers instead."),
    ("KRÏSLAGER", "The reserve fund everyone understands."),
];

fn label(p: &Product) -> (&'static str, &'static str) {
    LABELS
        .get(p.kind as usize)
        .copied()
        .unwrap_or(("PANDAKEA", p.name))
}

fn departments(store: &Store) -> Vec<&Product> {
    let mut first = Vec::new();
    for p in &store.items {
        if !first
            .iter()
            .any(|q: &&Product| q.department == p.department)
        {
            first.push(p);
        }
    }
    first
}

fn products<'a>(store: &'a Store, department: &str) -> Vec<&'a Product> {
    store
        .items
        .iter()
        .filter(|p| p.department == department)
        .collect()
}

fn price(p: &Product) -> String {
    if p.price == 0 {
        tr("Free")
    } else {
        money(u64::from(p.price))
    }
}

fn actions(store: &Store, p: &Product) -> Vec<(Row, Action)> {
    let mut rows = Vec::new();
    let mut add = |text: &str, value: Option<String>, action: Action| {
        rows.push((
            Row {
                value,
                ..Row::of(RowKind::Button, None, tr(text))
            },
            action,
        ));
    };
    let Some(home) = store.home else {
        add("Back to collection", None, Action::Stay);
        return rows;
    };
    let fits = store.free >= p.slots;
    if p.bought != 0 && (p.stored == 0 || fits) {
        add(
            if p.stored > 0 {
                "Retrieve from storage"
            } else {
                "Move my piece"
            },
            Some(tr("Free")),
            Action::Preview(home, p.kind, false),
        );
    }
    if fits {
        let extra = p.bought > 0;
        add(
            if extra {
                "Preview another"
            } else {
                "Preview in room"
            },
            Some(price(p)),
            Action::Preview(home, p.kind, extra),
        );
    } else {
        add("Make room", Some(tr("My furniture")), Action::Edit(home));
    }
    rows
}

impl Browser {
    pub(super) fn act(&mut self, act: u32, store: &Store) -> Action {
        if act & BACK != 0 {
            self.screen = match self.screen {
                Screen::Departments => return Action::Close,
                Screen::Products => Screen::Departments,
                Screen::Detail => Screen::Products,
            };
            self.shown = None;
            return Action::Stay;
        }
        let depts = departments(store);
        let n = depts.len();
        let confirm =
            act & CONFIRM != 0 && act & (UP | DOWN | LEFT | RIGHT | PREV_PAGE | NEXT_PAGE) == 0;
        match self.screen {
            Screen::Departments => {
                self.aisle = moved(self.aisle, n + 1, act).min(n);
                if confirm {
                    if let Some(p) = depts.get(self.aisle) {
                        self.item = 0;
                        self.screen = Screen::Products;
                        tracing::info!("Pandakea: department {}", p.department);
                    } else if let Some(home) = store.home {
                        return Action::Edit(home);
                    }
                }
            }
            Screen::Products | Screen::Detail => {
                let Some(first) = depts.get(self.aisle) else {
                    self.screen = Screen::Departments;
                    return Action::Stay;
                };
                let items = products(store, first.department);
                if self.screen == Screen::Products {
                    self.item = if act & (LEFT | PREV_PAGE) != 0 {
                        self.item.saturating_sub(5)
                    } else if act & (RIGHT | NEXT_PAGE) != 0 {
                        (self.item + 5).min(items.len() - 1)
                    } else {
                        moved(self.item, items.len(), act).min(items.len() - 1)
                    };
                    if confirm {
                        self.button = 0;
                        self.screen = Screen::Detail;
                        tracing::info!("Pandakea: product {}", items[self.item].name);
                    }
                } else if let Some(&p) = items.get(self.item) {
                    let options = actions(store, p);
                    self.button = moved(self.button, options.len(), act).min(options.len() - 1);
                    if confirm {
                        if self.shown.as_ref() != Some(&(store.home, p.clone(), store.free)) {
                            self.button = 0;
                            return Action::Stay;
                        }
                        let action = options[self.button].1;
                        if action == Action::Stay {
                            self.screen = Screen::Products;
                        }
                        return action;
                    }
                }
            }
        }
        Action::Stay
    }

    pub(super) fn page(&mut self, store: &Store, money: Option<String>) -> Page {
        let depts = departments(store);
        let mut out = Page {
            back: true,
            money,
            ..Page::default()
        };
        out.footer = Some(match store.home {
            None => tr("Visit your home to preview and place items."),
            Some(key) => {
                let name = shop::catalog()
                    .iter()
                    .find(|e| e.key == key)
                    .map(shop::shown)
                    .unwrap_or_else(|| tr("Your home"));
                tr_args("{0}  ·  {1} free slots", &[&name, &store.free.to_string()])
            }
        });
        if self.aisle >= depts.len() {
            self.screen = Screen::Departments;
            self.aisle = depts.len();
        }
        self.shown = None;
        if self.screen == Screen::Departments {
            out.title = tr("Shop by department");
            out.back_to = Some(tr("Phone"));
            out.kicker = Some(tr_args("{0} items", &[&store.items.len().to_string()]));
            out.showroom = Some(Showroom::Departments(
                depts.iter().map(|p| p.kind).collect(),
            ));
            for p in depts {
                let count = store
                    .items
                    .iter()
                    .filter(|i| i.department == p.department)
                    .count();
                out.rows.push(Row {
                    value: Some(count.to_string()),
                    ..Row::item(None, tr(p.department))
                });
            }
            out.rows.push(Row {
                disabled: store.home.is_none(),
                ..Row::item(None, tr("My furniture"))
            });
            out.chosen = Some(self.aisle);
            return out;
        }
        let department = depts[self.aisle].department;
        let items = products(store, department);
        self.item = self.item.min(items.len() - 1);
        if self.screen == Screen::Products {
            out.title = tr(department);
            out.back_to = Some(tr("Departments"));
            out.kicker = Some(tr_args("{0} items", &[&items.len().to_string()]));
            out.showroom = Some(Showroom::Products(items.iter().map(|p| p.kind).collect()));
            for p in items {
                let (code, _) = label(p);
                out.rows.push(Row {
                    value: Some(price(p)),
                    detail: Some(code.into()),
                    tag: (p.bought != 0).then(|| tr_args("{0} owned", &[&p.bought.to_string()])),
                    ..Row::item(None, p.name)
                });
            }
            out.chosen = Some(self.item);
        } else {
            let p = items[self.item];
            let (code, line) = label(p);
            let options = actions(store, p);
            self.button = self.button.min(options.len() - 1);
            self.shown = Some((store.home, p.clone(), store.free));
            out.title = p.name.into();
            out.kicker = Some(code.into());
            out.back_to = Some(tr(department));
            out.showroom = Some(Showroom::Item(p.kind));
            out.chosen = Some(self.button);
            out.rows = options.into_iter().map(|(row, _)| row).collect();
            out.notice = Some(line.into());
            out.rows.push(Row {
                value: Some(price(p)),
                detail: Some(match store.home {
                    None => tr("Open Pandakea inside a home you own."),
                    Some(_) if p.slots > store.free => {
                        tr("Store furniture to free space for a new piece.")
                    }
                    _ => tr("Pay only when you confirm placement."),
                }),
                ..Row::of(RowKind::State, None, tr("Price"))
            });
            let space = if p.slots == 1 {
                tr("1 slot")
            } else {
                tr_args("{0} slots", &[&p.slots.to_string()])
            };
            let summary = if store.home.is_some() {
                tr_args("{0}   ·   {1} bought   ·   {2} stored", &[&space, &p.bought.to_string(), &p.stored.to_string()])
            } else {
                tr_args("Room needed   ·   {0}", &[&space])
            };
            out.rows.push(Row::of(RowKind::State, None, summary));
        }
        out
    }
}

#[cfg(test)]
mod browse_tests {
    use super::*;

    #[test]
    fn each_product_has_its_own_catalogue_name() {
        let catalog = include_str!("../../../../apps/larp/src/shopfurnitureplan.rs");
        let count = catalog.lines().filter(|line| line.trim_start().starts_with("item(K::FURNITURE_")).count();
        assert!((108..=1024).contains(&count));
        assert_eq!(LABELS.len(), count);
        for (i, (brand, line)) in LABELS.iter().enumerate() {
            assert!(!LABELS[..i].iter().any(|(old, _)| old == brand));
            assert!(!line.is_empty() && line.chars().count() <= 42);
        }
    }

    fn showroom(home: Option<u32>) -> Store {
        Store {
            home,
            free: 1,
            items: (0..8u16)
                .map(|kind| Product {
                    kind,
                    name: "Chair",
                    department: "Seating",
                    price: 79,
                    slots: 1,
                    bought: 0,
                    stored: 0,
                })
                .collect(),
        }
    }

    #[test]
    fn browse_away_then_use_the_physical_room() {
        let mut b = Browser::default();
        let mut s = showroom(None);
        assert_eq!(b.act(CONFIRM, &s), Action::Stay);
        b.act(RIGHT, &s);
        assert_eq!(b.item, 5);
        b.act(CONFIRM, &s);
        b.page(&s, None);
        assert_eq!(b.act(CONFIRM, &s), Action::Stay);
        assert_eq!(b.screen, Screen::Products);
        s.home = Some(123);
        b.act(CONFIRM, &s);
        let page = b.page(&s, None);
        assert_eq!(page.showroom, Some(Showroom::Item(5)));
        assert_eq!(b.act(CONFIRM, &s), Action::Preview(123, 5, false));
        s.home = Some(124);
        assert_eq!(b.act(CONFIRM, &s), Action::Stay);
        b.page(&s, None);
        s.items[5].price = 80;
        assert_eq!(b.act(CONFIRM, &s), Action::Stay);
    }

    #[test]
    fn buying_an_extra_copy_is_a_separate_choice_and_requires_space() {
        let mut b = Browser::default();
        let mut s = showroom(Some(124));
        s.items[0].bought = 2;
        s.items[0].stored = 1;
        b.act(CONFIRM, &s);
        b.act(CONFIRM, &s);
        let p = b.page(&s, None);
        assert_eq!(p.rows[0].label, tr("Retrieve from storage"));
        assert_eq!(b.act(CONFIRM, &s), Action::Preview(124, 0, false));
        b.act(DOWN, &s);
        assert_eq!(b.act(CONFIRM, &s), Action::Preview(124, 0, true));
        s.free = 0;
        assert_eq!(b.act(CONFIRM, &s), Action::Stay);
        b.page(&s, None);
        assert_eq!(b.act(CONFIRM, &s), Action::Edit(124));
        s.items[0].stored = 0;
        b.page(&s, None);
        assert_eq!(b.act(CONFIRM, &s), Action::Preview(124, 0, false));
        for _ in 0..2 {
            assert_eq!(b.act(BACK, &s), Action::Stay);
        }
        assert_eq!(b.act(BACK, &s), Action::Close);
    }
}
