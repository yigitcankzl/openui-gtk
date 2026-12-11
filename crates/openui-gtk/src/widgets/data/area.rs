//! `DataArea`: a `gtk::DrawingArea` that carries a typed state, so a factory's `update` can
//! reach the state its draw function reads (charts, SVG, math, images).

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct DataArea {
        pub state: RefCell<Option<Rc<dyn Any>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DataArea {
        const NAME: &'static str = "OpenUiDataArea";
        type Type = super::DataArea;
        type ParentType = gtk::DrawingArea;
    }

    impl ObjectImpl for DataArea {}
    impl WidgetImpl for DataArea {}
    impl DrawingAreaImpl for DataArea {}
}

glib::wrapper! {
    /// A drawing area with an attached `Rc<T>` state (see [`DataArea::state`]).
    pub struct DataArea(ObjectSubclass<imp::DataArea>)
        @extends gtk::DrawingArea, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl DataArea {
    /// A new area with the given accessible role (construct-only in GTK).
    pub fn new(role: gtk::AccessibleRole) -> Self {
        glib::Object::builder().property("accessible-role", role).build()
    }

    /// Attaches `state`; the draw function and `update` share it through [`DataArea::state`].
    pub fn set_state<T: 'static>(&self, state: Rc<T>) {
        *self.imp().state.borrow_mut() = Some(state);
    }

    /// The attached state when it has type `T`.
    pub fn state<T: 'static>(&self) -> Option<Rc<T>> {
        self.imp().state.borrow().clone()?.downcast::<T>().ok()
    }

    /// The state of a widget that is a `DataArea` with state `T`.
    pub fn state_of<T: 'static>(widget: &gtk::Widget) -> Option<Rc<T>> {
        widget.downcast_ref::<DataArea>()?.state::<T>()
    }
}

/// Keeps a drawing's height in proportion to its allocated width (GTK has no aspect-ratio
/// layout for drawing areas). `height_for(width)` gives the wanted height in px.
pub fn follow_width(area: &DataArea, height_for: impl Fn(i32) -> i32 + 'static) {
    area.connect_resize(move |a, w, _h| {
        let want = height_for(w).max(1);
        if a.content_height() != want {
            // Changing the request inside a size-allocate is not allowed; defer it.
            let a = a.clone();
            glib::idle_add_local_once(move || {
                if a.content_height() != want {
                    a.set_content_height(want);
                }
            });
        }
    });
}

mod imp_box {
    use super::*;

    #[derive(Default)]
    pub struct DataBox {
        pub state: RefCell<Option<Rc<dyn Any>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for DataBox {
        const NAME: &'static str = "OpenUiDataBox";
        type Type = super::DataBox;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for DataBox {}
    impl WidgetImpl for DataBox {}
    impl BoxImpl for DataBox {}
}

glib::wrapper! {
    /// A `gtk::Box` with an attached `Rc<T>` state, for container-like data widgets.
    pub struct DataBox(ObjectSubclass<imp_box::DataBox>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl DataBox {
    pub fn new(orientation: gtk::Orientation, spacing: i32, role: gtk::AccessibleRole) -> Self {
        glib::Object::builder()
            .property("orientation", orientation)
            .property("spacing", spacing)
            .property("accessible-role", role)
            .build()
    }

    pub fn set_state<T: 'static>(&self, state: Rc<T>) {
        *self.imp().state.borrow_mut() = Some(state);
    }

    pub fn state<T: 'static>(&self) -> Option<Rc<T>> {
        self.imp().state.borrow().clone()?.downcast::<T>().ok()
    }

    pub fn state_of<T: 'static>(widget: &gtk::Widget) -> Option<Rc<T>> {
        widget.downcast_ref::<DataBox>()?.state::<T>()
    }
}
