use crate::common::Blend;
use crate::common::Font;
use crate::common::FontString;
use crate::common::Mouse;
use crate::common::Paint;
use crate::common::ProjectedMesh;
use crate::common::Rgba;
use crate::common::rgba_color;
use crate::interface::ControlNotification;
use crate::interface::IDataViewOwner;
use crate::interface::IWindowSetup;
use crate::interface::InterfaceColors;
use crate::interface::InterfaceSound;
use crate::interface::InterfaceSoundId;
use crate::interface::KeyMap;
use crate::interface::LinkTree;
use crate::interface::LinkTreeBase;
use crate::interface::Window3D;
use crate::interface::Window3DBase;
use crate::interface::WindowCommand;
use crate::interface::WindowControl;
use crate::interface::WindowControlBase;
use crate::interface::WindowEvent;
use crate::interface::WindowEventType;
use crate::interface::WindowManager;
use crate::interface::WireControls;
use glam::{Vec2, Vec3};
use std::cell::Cell;
use std::cell::RefCell;
use std::rc::Rc;
use std::rc::Weak;

/** Where the open list of a drop-down lies, below the upper edge of its box or above it. */
struct OpenList {
    top: f32,
    rows: usize,
}

/** A box that shows what is chosen. A click opens a list of all there is to choose from. */
pub struct DropDown {
    pub this: Weak<Self>,
    pub base: WindowControlBase,
    origin: Cell<Vec3>,
    size: Cell<Vec2>,
    label: RefCell<String>,
    choices: RefCell<Vec<String>>,
    chosen: Cell<Option<usize>>,
    first_shown: Cell<usize>,
    is_open: Cell<bool>,
    is_dragging: Cell<bool>,
    grayed: Cell<bool>,
    text: Rc<dyn FontString>,
}

impl DropDown {
    const FONT: &str = "ItemName";
    const MOST_ROWS: usize = 12;
    /** The part of the page that a list may cover. */
    const HIGHEST: f32 = 0.28;
    const LOWEST: f32 = -0.31;
    const TEXT_MARGIN: f32 = 0.008;
    const ARROW_SIZE: f32 = 0.0045;
    const BAR_WIDTH: f32 = 0.008;
    const LINE_WIDTH: f32 = WireControls::FRAME_LINE_WIDTH * 0.5;
    const BACKGROUND: [u8; 4] = [6, 17, 28, 255];

    pub fn new() -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            base: WindowControlBase::new(),
            origin: Cell::default(),
            size: Cell::default(),
            label: RefCell::default(),
            choices: RefCell::default(),
            chosen: Cell::default(),
            first_shown: Cell::default(),
            is_open: Cell::default(),
            is_dragging: Cell::default(),
            grayed: Cell::default(),
            text: Font::create_string(),
        })
    }
    pub fn rc(&self) -> Rc<Self> {
        self.this
            .upgrade()
            .expect("The object is no longer shared.")
    }
    /** `position` is the upper left corner of the box. */
    pub fn initialize(&self, position: Vec3, size: Vec2) {
        self.origin.set(position);
        self.size.set(size);
    }
    /** Shows a label in the box, which is none of the choices if none of them is chosen. */
    pub fn set_choices(&self, choices: Vec<String>, chosen: Option<usize>, label: String) {
        *self.choices.borrow_mut() = choices;
        *self.label.borrow_mut() = label;
        self.chosen.set(chosen);
    }
    pub fn set_grayed(&self, grayed: bool) {
        self.grayed.set(grayed);
    }
    pub fn is_open(&self) -> bool {
        self.is_open.get()
    }
    fn open(&self) {
        let count = self.choices.borrow().len();
        if count == 0 {
            return;
        }
        self.is_open.set(true);
        let rows = self.open_list().rows;
        let chosen = self.chosen.get().unwrap_or(0);
        self.show_from(chosen.saturating_sub(rows / 2));
        WindowManager::set_capture_window3_d(self.rc());
        InterfaceSound::play_or_restart(InterfaceSoundId::SelectItem);
    }
    pub fn close(&self) {
        if self.is_open.replace(false) {
            self.is_dragging.set(false);
            WindowManager::release_capture(Some(&self.window3_d_rc()));
        }
    }
    fn choose(&self, choice: usize) {
        self.close();
        InterfaceSound::play_or_restart(InterfaceSoundId::SelectItem);
        if self.chosen.get() != Some(choice) {
            self.notify_parent(ControlNotification::ScrollChanged, choice as i32);
        }
    }
    fn show_from(&self, first: usize) {
        let last = self.choices.borrow().len() - self.open_list().rows;
        self.first_shown.set(first.min(last));
    }
    /** Below the box if there is room for all of it, else where there is more room. */
    fn open_list(&self) -> OpenList {
        let height = self.size.get().y;
        let top = self.base.base.transform.get().translation.y;
        let fitting = |room: f32| (room / height).max(1.0) as usize;
        let below = fitting(top - height - Self::LOWEST);
        let above = fitting(Self::HIGHEST - top);
        let rows = self.choices.borrow().len().min(Self::MOST_ROWS);
        if below >= rows || below >= above {
            OpenList {
                top: -height,
                rows: rows.min(below),
            }
        } else {
            let rows = rows.min(above);
            OpenList {
                top: rows as f32 * height,
                rows,
            }
        }
    }
    /** Where the mouse points to, seen from the upper left corner of the box. */
    fn pointed_at(&self) -> Vec2 {
        let place = self.base.base.transform.get().translation;
        let mouse = WindowManager::mouse_position();
        (mouse * (place.z / mouse.z) - place).truncate()
    }
    fn is_on_box(&self, point: Vec2) -> bool {
        let size = self.size.get();
        (0.0..size.x).contains(&point.x) && (-size.y..0.0).contains(&point.y)
    }
    /** How far below the upper edge of the list a place is, in rows. */
    fn rows_down(&self, point: Vec2) -> f32 {
        (self.open_list().top - point.y) / self.size.get().y
    }
    fn is_on_list(&self, point: Vec2) -> bool {
        self.is_open()
            && (0.0..self.size.get().x).contains(&point.x)
            && (0.0..self.open_list().rows as f32).contains(&self.rows_down(point))
    }
    fn has_bar(&self) -> bool {
        self.choices.borrow().len() > self.open_list().rows
    }
    fn is_on_bar(&self, point: Vec2) -> bool {
        self.has_bar()
            && self.is_on_list(point)
            && point.x >= self.size.get().x - Self::BAR_WIDTH * 1.5
    }
    fn choice_at(&self, point: Vec2) -> Option<usize> {
        (self.is_on_list(point) && !self.is_on_bar(point) && !self.is_dragging.get())
            .then(|| self.first_shown.get() + self.rows_down(point) as usize)
    }
    /** Has the middle of the list go to where the bar is held. */
    fn drag_to(&self, point: Vec2) {
        let rows = self.open_list().rows as f32;
        let count = self.choices.borrow().len() as f32;
        let middle = self.rows_down(point) / rows * count;
        self.show_from((middle - rows / 2.0).round().max(0.0) as usize);
    }

    fn mesh(&self) -> ProjectedMesh {
        ProjectedMesh::new(
            WindowManager::camera(),
            self.window3_d_base().transform.get(),
        )
    }
    fn draw_frame(&self, top: f32, height: f32, color: Rgba) {
        let place = self.window3_d_base().transform.get().translation;
        let width = self.size.get().x;
        let corners = [
            (0.0, top),
            (width, top),
            (width, top - height),
            (0.0, top - height),
        ]
        .map(|(x, y)| place + Vec3::new(x, y, 0.0));
        let line = |alpha: u8| WireControls::pack_color(alpha, color.r, color.g, color.b);
        for (index, &corner) in corners.iter().enumerate() {
            let next = corners[(index + 1) % corners.len()];
            WireControls::add_line(corner, next, line(color.a), line(0), Self::LINE_WIDTH);
        }
    }
    /** Draws a text in the middle of a row, cut off where the row ends. */
    fn draw_text(&self, text: &str, top: f32, right: f32, color: Rgba) {
        let row = self.size.get();
        let place = self.window3_d_base().transform.get().translation;
        let corner = Font::to_screen(place + Vec3::new(Self::TEXT_MARGIN, top, 0.0));
        let room = Font::size_to_screen(right - Self::TEXT_MARGIN, row.y, place.z);
        self.text.set_font(Font::find_font(Some(Self::FONT)));
        self.text.set_text(Some(text));
        let size = self.text.get_size();
        let down = (room.y.abs() - size.height as f32) * 0.5;
        Font::set_color(color);
        let cut = (size.width as f32 - room.x.abs()).max(0.0);
        self.text.draw(&[corner.x, corner.y + down], 0.0, cut);
    }
    fn draw_box(&self) {
        let size = self.size.get();
        let color = if self.grayed.get() {
            InterfaceColors::gray()
        } else if self.is_open() {
            InterfaceColors::yellow()
        } else if self.is_under_mouse() {
            InterfaceColors::blink()
        } else {
            InterfaceColors::light_blue()
        };
        self.draw_frame(0.0, size.y, color);
        let arrow = Self::ARROW_SIZE;
        let middle = Vec2::new(size.x - arrow * 3.0, -size.y * 0.5);
        let mut mesh = self.mesh();
        mesh.polygon(
            &[
                [middle.x - arrow, middle.y + arrow * 0.6, 0.0, 0.0],
                [middle.x + arrow, middle.y + arrow * 0.6, 0.0, 0.0],
                [middle.x, middle.y - arrow * 0.6, 0.0, 0.0],
            ],
            rgba_color(&[color.r, color.g, color.b, color.a]),
        );
        mesh.draw(&Paint::flat(Blend::ALPHA));
        self.draw_text(&self.label.borrow(), 0.0, size.x - arrow * 5.0, color);
    }
    fn is_under_mouse(&self) -> bool {
        WindowManager::mouse_over().is_some_and(|window| crate::interface::is_window(&window, self))
    }
    /** Draws the list if it is open. It covers what lies under it, so everything else has to be drawn already. */
    pub fn draw_list(&self) {
        if !self.is_open() || !self.base.base.visible.get() {
            return;
        }
        let size = self.size.get();
        let list = self.open_list();
        let height = list.rows as f32 * size.y;
        let bar = if self.has_bar() { Self::BAR_WIDTH } else { 0.0 };
        let lit = self.choice_at(self.pointed_at());
        let light = InterfaceColors::light_blue();
        let mut mesh = self.mesh();
        let mut fill = |left: f32, top: f32, right: f32, bottom: f32, color: [u8; 4]| {
            let corners = [[left, top], [right, top], [right, bottom], [left, bottom]];
            let corners = corners.map(|[x, y]| [x, y, 0.0, 0.0]);
            mesh.polygon(&corners, rgba_color(&color));
        };
        fill(0.0, list.top, size.x, list.top - height, Self::BACKGROUND);
        let first = self.first_shown.get();
        if let Some(lit) = lit {
            let top = list.top - (lit - first) as f32 * size.y;
            let color = [light.r, light.g, light.b, 60];
            fill(0.0, top, size.x - bar, top - size.y, color);
        }
        let choices = self.choices.borrow();
        if bar > 0.0 {
            let share = |row: usize| list.top - height * row as f32 / choices.len() as f32;
            let color = [light.r, light.g, light.b, 150];
            let left = size.x - bar * 0.75;
            let (top, bottom) = (share(first), share(first + list.rows));
            fill(left, top, size.x - bar * 0.25, bottom, color);
        }
        mesh.draw(&Paint::flat(Blend::ALPHA));
        for (row, choice) in choices.iter().enumerate().skip(first).take(list.rows) {
            let color = if self.chosen.get() == Some(row) {
                InterfaceColors::yellow()
            } else {
                light
            };
            let top = list.top - (row - first) as f32 * size.y;
            self.draw_text(choice, top, size.x - bar, color);
        }
        self.draw_frame(list.top, height, light);
        WireControls::flush();
        Font::flush();
    }
}

impl LinkTree<dyn Window3D> for DropDown {
    fn link_tree_base(&self) -> &LinkTreeBase<dyn Window3D> {
        &self.base.base.base
    }
    fn link_tree_rc(&self) -> Rc<dyn LinkTree<dyn Window3D>> {
        self.rc()
    }
}

impl Window3D for DropDown {
    fn window3_d_base(&self) -> &Window3DBase {
        &self.base.base
    }
    fn window3_d_rc(&self) -> Rc<dyn Window3D> {
        self.rc()
    }
    fn delete(&self) {
        self.close();
        crate::interface::window_control_delete(self)
    }
    fn as_control(&self) -> Option<Rc<dyn WindowControl>> {
        crate::interface::window_control_as_control(self)
    }
    fn hit_test(&self, _mouse: Vec3) -> bool {
        let point = self.pointed_at();
        if self.is_on_box(point) && !self.is_open() {
            self.notify_parent(ControlNotification::MouseOver, 0);
        }
        self.is_on_box(point) || self.is_on_list(point)
    }
    fn move_to(&self, position: Vec3) {
        crate::interface::window_control_move_to(self, position + self.origin.get())
    }
    fn setup(
        &self,
        parent: Option<&Rc<dyn Window3D>>,
        setup: Option<&Rc<dyn IWindowSetup>>,
    ) -> bool {
        crate::interface::window3_d_setup(self, parent, setup)
    }
    fn on_close(&self) {
        self.close();
        crate::interface::window_control_on_close(self)
    }
    fn hide(&self) {
        self.close();
        let base = self.window3_d_base();
        base.active.set(false);
        base.visible.set(false);
    }
    fn on_mouse_over(&self, _mouse: Vec3) {
        if self.is_dragging.get() {
            self.drag_to(self.pointed_at());
        }
    }
    fn on_mouse_wheel(&self) -> bool {
        if !self.is_open() {
            return false;
        }
        let first = self.first_shown.get();
        self.show_from(if Mouse::wheel() > 0 {
            first.saturating_sub(1)
        } else {
            first + 1
        });
        true
    }
    fn on_mouse_button(&self, mouse_event: &Rc<WindowEvent>) -> bool {
        let point = self.pointed_at();
        if mouse_event.key.get() != KeyMap::KEY_BUTTON0 {
            return self.is_open();
        }
        if mouse_event.r#type.get() == WindowEventType::Released {
            if !self.is_dragging.replace(false)
                && let Some(choice) = self.choice_at(point)
            {
                self.choose(choice);
            }
        } else if !self.is_open() {
            if !self.is_on_box(point) || self.grayed.get() {
                return false;
            }
            self.open();
        } else if self.is_on_bar(point) {
            self.is_dragging.set(true);
            self.drag_to(point);
        } else if !self.is_on_list(point) {
            self.close();
        }
        true
    }
    fn handle_command(
        &self,
        command: WindowCommand,
        sender: Option<&Rc<dyn WindowControl>>,
        value: i32,
    ) -> bool {
        crate::interface::window_control_handle_command(self, command, sender, value)
    }
    fn draw(&self) {
        self.draw_box();
    }
}

impl WindowControl for DropDown {
    fn window_control_base(&self) -> &WindowControlBase {
        &self.base
    }
    fn window_control_rc(&self) -> Rc<dyn WindowControl> {
        self.rc()
    }
}

impl IDataViewOwner for DropDown {}
