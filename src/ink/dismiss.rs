//! Hit testing uses the actual paint order and erasures, in video space.
//! The status layer and flattened history never become interactive.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Item(usize),
    Shape(usize),
}

impl Ink {
    pub(crate) fn hit(
        &self,
        point: (i32, i32),
        size: (u32, u32),
        view: Option<View>,
    ) -> Option<Target> {
        let (x, y) = point;
        if x < 0 || y < 0 || x as u32 >= size.0 || y as u32 >= size.1 {
            return None;
        }
        let view = view.unwrap_or(View {
            x: 0.,
            y: 0.,
            width: self.width as f32,
            height: self.height as f32,
            status: false,
        });
        let x = view.x + (x as f32 + 0.5) * view.width / size.0 as f32;
        let y = view.y + (y as f32 + 0.5) * view.height / size.1 as f32;
        let probe = Rect::from_xywh(x - 2.5, y - 2.5, 5., 5.)?;
        let offset = Transform::from_translate(-probe.left(), -probe.top());
        let mut sample = Pixmap::new(5, 5)?;
        for (index, item) in self.items.iter().enumerate().rev() {
            let bounds = match item {
                InkItem::Pen(stroke) => stroke.bounds,
                InkItem::Card(card) => card.bounds(),
            };
            if bounds.intersect(&probe).is_some() {
                item.paint(&mut sample, offset, self.width, self.height, None)
                    .ok()?;
                if !empty(&sample) {
                    return Some(Target::Item(index));
                }
            }
        }
        for (index, shape) in self.shapes.iter().enumerate().rev() {
            self.draw_shape(&mut sample, offset, shape).ok()?;
            if !empty(&sample) {
                return Some(Target::Shape(index));
            }
        }
        None
    }

    pub(crate) fn dismiss(&mut self, target: Target) -> bool {
        match target {
            Target::Item(index) if index < self.items.len() => {
                self.items.remove(index);
            }
            Target::Shape(index) if index < self.shapes.len() => {
                self.shapes.remove(index);
            }
            _ => return false,
        }
        self.can_stack = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn topmost_hit_maps_from_a_scaled_monitor_and_preserves_the_layer_below() -> Result<()> {
        let mut ink = Ink::new(800, 400);
        ink.apply(&json!({"type":"drawing.fill","x":490,"y":90,"width":40,"height":40}))?;
        ink.apply(&json!({"type":"computer.ink","tool":"pen","points":[[480,100],[550,100]]}))?;
        let view = Some(View {
            x: 400.,
            y: 0.,
            width: 400.,
            height: 400.,
            status: false,
        });
        let hit = |ink: &Ink| ink.hit((200, 150), (800, 600), view);
        assert_eq!(hit(&ink), Some(Target::Item(0)));
        assert_eq!(ink.hit((-2, 150), (800, 600), view), None);
        assert!(ink.dismiss(hit(&ink).unwrap()));
        assert_eq!(hit(&ink), Some(Target::Shape(0)));
        assert!(ink.dismiss(hit(&ink).unwrap()));
        assert!(hit(&ink).is_none() && ink.is_empty());
        assert!(!ink.dismiss(Target::Item(0)));
        Ok(())
    }

    #[test]
    fn clear_and_erased_pixels_do_not_offer_close_buttons() -> Result<()> {
        let mut ink = Ink::new(640, 360);
        ink.apply(&json!({"type":"computer.ink","tool":"pen","points":[[50,100],[250,100]]}))?;
        ink.apply(
            &json!({"type":"computer.ink","tool":"eraser","size":48,"points":[[150,90],[150,110]]}),
        )?;
        assert!(ink.hit((150, 100), (640, 360), None).is_none());
        assert!(ink.hit((60, 100), (640, 360), None).is_some());
        ink.apply(&json!({"type":"annotations.clear"}))?;
        assert!(ink.hit((60, 100), (640, 360), None).is_none());
        ink.apply(&json!({"type":"text1","points":[[120,130]],"text":"Only this reply"}))?;
        let InkItem::Card(card) = &ink.items[0] else {
            panic!()
        };
        let r = card.bounds();
        let point = (r.left() as i32 + 14, r.top() as i32 + 14);
        assert_eq!(ink.hit(point, (640, 360), None), Some(Target::Item(0)));
        Ok(())
    }
}
