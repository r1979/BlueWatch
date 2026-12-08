//! S07 spike: a dashboard-shaped Leptos CSR app (routes, a 500-row filtered table,
//! a live-updating signal and an SVG sparkline) to measure wasm size and load time.
use leptos::prelude::*;
use leptos_router::components::{A, Route, Router, Routes};
use leptos_router::hooks::use_params_map;
use leptos_router::path;

#[derive(Clone)]
struct Device {
    id: u32,
    name: String,
    kind: &'static str,
    rssi: i32,
}

fn fake_devices() -> Vec<Device> {
    const KINDS: [&str; 6] = ["Phone", "Tracker", "Watch", "Headphones", "Camera", "Unknown"];
    (0..500u32)
        .map(|i| Device {
            id: i,
            name: format!("device-{i:04}"),
            kind: KINDS[(i as usize) % KINDS.len()],
            rssi: -40 - (i as i32 * 7) % 60,
        })
        .collect()
}

#[component]
fn Dashboard() -> impl IntoView {
    let devices = StoredValue::new(fake_devices());
    let (filter, set_filter) = signal(String::new());
    let (tick, set_tick) = signal(0u32);
    set_interval(move || set_tick.update(|t| *t += 1), std::time::Duration::from_millis(500));
    let rows = move || {
        let f = filter.get().to_lowercase();
        devices.with_value(|d| {
            d.iter()
                .filter(|d| f.is_empty() || d.name.contains(&f) || d.kind.to_lowercase().contains(&f))
                .cloned()
                .collect::<Vec<_>>()
        })
    };
    let spark = move || {
        let t = tick.get();
        (0..60u32)
            .map(|x| format!("{},{}", x * 4, 20 + ((x + t) * 37 % 20)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    view! {
        <h1>"Dashboard"</h1>
        <svg width="240" height="40"><polyline points=spark fill="none" stroke="steelblue" /></svg>
        <p>"Live tick: " {tick}</p>
        <input placeholder="filter" on:input=move |ev| set_filter.set(event_target_value(&ev)) />
        <table>
            <tr><th>"Name"</th><th>"Type"</th><th>"RSSI"</th></tr>
            <For each=rows key=|d| d.id let:d>
                <tr>
                    <td><A href=format!("/devices/{}", d.id)>{d.name.clone()}</A></td>
                    <td>{d.kind}</td>
                    <td>{d.rssi}</td>
                </tr>
            </For>
        </table>
    }
}

#[component]
fn DeviceDetail() -> impl IntoView {
    let params = use_params_map();
    view! { <h1>"Device " {move || params.read().get("id").unwrap_or_default()}</h1> }
}

#[component]
fn App() -> impl IntoView {
    view! {
        <Router>
            <nav><A href="/">"Dashboard"</A><A href="/about">"About"</A></nav>
            <Routes fallback=|| "Not found">
                <Route path=path!("/") view=Dashboard />
                <Route path=path!("/devices/:id") view=DeviceDetail />
                <Route path=path!("/about") view=|| view! { <p>"S07 spike"</p> } />
            </Routes>
        </Router>
    }
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}
