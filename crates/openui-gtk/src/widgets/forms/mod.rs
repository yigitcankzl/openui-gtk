//! Native input, action and form components (Intelligent UI "Inputs" group): `Button`,
//! `IconButton`, `Pressable`, `Input`, `TextArea`, `Select`, `SegmentedControl`, `Slider`,
//! `Checkbox`, `RadioGroup`, `DatePicker`, `Timer`, `Form`.
//!
//! Binding, form-field and validation rules live in `crate::bindings` (no GTK); these
//! factories only draw them and report user input through [`crate::NodeHandle`].

use std::rc::Rc;

use crate::registry::Registry;

mod buttons;
mod choice;
mod css;
mod date;
mod field;
mod icons;
mod slider;
mod text;
mod timer;

/// Registers the input factories (replacing any earlier ones with the same names).
pub(crate) fn register(r: &mut Registry) {
    r.insert("Button", Rc::new(buttons::ButtonFactory));
    r.insert("IconButton", Rc::new(buttons::IconButtonFactory));
    r.insert("Pressable", Rc::new(buttons::PressableFactory));
    r.insert("Form", Rc::new(buttons::FormFactory));
    r.insert("Input", Rc::new(text::InputFactory));
    r.insert("TextArea", Rc::new(text::TextAreaFactory));
    r.insert("Select", Rc::new(choice::SelectFactory));
    r.insert("SegmentedControl", Rc::new(choice::SegmentedFactory));
    r.insert("RadioGroup", Rc::new(choice::RadioGroupFactory));
    r.insert("Checkbox", Rc::new(choice::CheckboxFactory));
    r.insert("Slider", Rc::new(slider::SliderFactory));
    r.insert("DatePicker", Rc::new(date::DatePickerFactory::default()));
    r.insert("Timer", Rc::new(timer::TimerFactory::default()));
}
