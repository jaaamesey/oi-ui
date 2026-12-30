use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    /// Functions sit next to what they use. Whatever asks one keeps up with all it reads.
    App() =
        mut bill := 84.0
        mut people := 3
        mut percent := 10
        tip := |percent: i32| bill * percent as f32 / 100.0
        each := |percent: i32| (bill + tip(percent)) / people as f32
        money := |amount: f32| "${amount:.2}"
        invite := |more: i32| people = (people + more).max(1)

        <page width=100>
            <text role=heading style=headline>"Split the bill"</>
            <v bg=surface r=xl shadow=2 pad=6 gap=5>
                <text style=display color=primary place=center>{money(each(percent))}</>
                <text color=on_surface_dim place=center>
                    "each, with {money(tip(percent))} of {money(bill + tip(percent))} for the waiter"
                </>
                <h gap=2 align=center>
                    <btn look=soft onClick={|| invite(-1)}>"-"</>
                    <text w=fill align=center>"{people} people"</>
                    <btn look=soft onClick={|| invite(1)}>"+"</>
                </>
                <Choices all={[0, 10, 15, 20]} says={|p| "{p}% makes {money(each(p))}"} chosen={mut percent} />
            </>
        </>

    /// It's handed a function, and asks it what to say about each.
    Choices(all: Vec<i32>, says: Fn(i32) -> Str, mut chosen: i32) =
        <v gap=2>
            for choice in all {
                <btn look={if choice == chosen { Look::Filled } else { Look::Outline }} onClick={|| chosen = choice}>
                    {says(choice)}
                </>
            }
        </>
}
