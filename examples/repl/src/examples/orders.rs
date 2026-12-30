use oi_ui_kit::prelude::*;

oi_ui::launch!(App);

ui! {
    enum Order {
        Cooking { seconds: i32 },
        Eaten { stars: usize },
    }

    App() =
        mut orders :=
            [("Soup", 3), ("Noodles", 6), ("Pie", 12)].map(|(name, seconds)| (name, Order::Cooking { seconds }))

        <page width=100>
            <text role=heading style=headline>"Orders"</>
            <v bg=surface r=xl shadow=2 clip>
                for mut order in orders {
                    <h px=4 h=14 gap=2 align=center>
                        <text w=fill>{order.0}</>
                        <Status order={mut order.1} />
                    </>
                }
            </>
        </>

    Status(mut order: Order) =
        gone := every(1000)

        match order {
            Order::Cooking { seconds } if gone < seconds => <text color=on_surface_dim>"{seconds - gone} s left"</>,
            Order::Cooking { .. } => <btn onClick={|| order = Order::Eaten { stars: 5 }}>"Eat it"</>,
            Order::Eaten { stars } => <text>"{stars} out of 5"</>,
        }
}
