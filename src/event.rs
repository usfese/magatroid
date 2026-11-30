use std::{
    any::{Any, TypeId},
    collections::HashMap,
};

use crate::ecs::world::World;

struct EventChannel<T> {
    pending: Vec<T>,
    listeners: Vec<Box<dyn FnMut(&T, &mut World)>>,
}

trait ErasedChannel {
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn dispatch(&mut self, world: &mut World);
    fn clear_pending(&mut self);
}

impl<T: 'static> ErasedChannel for EventChannel<T> {
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn dispatch(&mut self, world: &mut World) {
        for event in self.pending.drain(..) {
            for listener in &mut self.listeners {
                listener(&event, world);
            }
        }
    }

    fn clear_pending(&mut self) {
        self.pending.clear();
    }
}

pub struct EventEmitter {
    channels: HashMap<TypeId, Box<dyn ErasedChannel>>,
}

impl EventEmitter {
    pub fn new() -> Self {
        Self {
            channels: HashMap::new(),
        }
    }

    fn channel<T: 'static>(&mut self) -> &mut EventChannel<T> {
        let channel = self.channels.entry(TypeId::of::<T>()).or_insert_with(|| {
            Box::new(EventChannel::<T> {
                pending: Vec::new(),
                listeners: Vec::new(),
            })
        });
        channel
            .as_any_mut()
            .downcast_mut()
            .expect("事件类型和队列类型不一致。")
    }

    pub fn on<T: 'static>(&mut self, callback: impl FnMut(&T, &mut World) + 'static) {
        self.channel::<T>().listeners.push(Box::new(callback));
    }

    pub fn emit<T: 'static>(&mut self, event: T) {
        self.channel::<T>().pending.push(event);
    }

    pub fn dispatch(&mut self, world: &mut World) {
        for channel in self.channels.values_mut() {
            channel.dispatch(world);
        }
    }

    /// 清空待分发事件，保留监听器。
    pub fn clear_pending(&mut self) {
        for channel in self.channels.values_mut() {
            channel.clear_pending();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecs::component::Component;

    #[derive(Default)]
    struct Log(Vec<(u8, i32)>);
    impl Component for Log {}

    struct Damage(i32);
    struct Heal(i32);

    #[test]
    fn dispatch_broadcasts_in_order_and_drains_events() {
        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, Log::default());
        let mut events = EventEmitter::new();
        for listener in [1, 2] {
            events.on::<Damage>(move |event, world| {
                world.get_mut::<Log>(entity).unwrap().0.push((listener, event.0));
            });
        }

        events.emit(Damage(10));
        events.emit(Damage(20));
        assert!(world.get::<Log>(entity).unwrap().0.is_empty());

        events.dispatch(&mut world);
        assert_eq!(
            world.get::<Log>(entity).unwrap().0,
            [(1, 10), (2, 10), (1, 20), (2, 20)]
        );

        events.dispatch(&mut world);
        assert_eq!(world.get::<Log>(entity).unwrap().0.len(), 4);
    }

    #[test]
    fn event_types_are_dispatched_only_to_matching_listeners() {
        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, Log::default());
        let mut events = EventEmitter::new();
        events.on::<Damage>(move |event, world| {
            world.get_mut::<Log>(entity).unwrap().0.push((1, event.0));
        });
        events.on::<Heal>(move |event, world| {
            world.get_mut::<Log>(entity).unwrap().0.push((2, event.0));
        });
        events.emit(Damage(10));
        events.emit(Heal(20));

        events.dispatch(&mut world);
        let log = &world.get::<Log>(entity).unwrap().0;
        assert_eq!(log.len(), 2);
        assert!(log.contains(&(1, 10)));
        assert!(log.contains(&(2, 20)));
    }

    #[test]
    fn listeners_registered_before_dispatch_receive_pending_events() {
        let mut world = World::new();
        let entity = world.spawn();
        world.insert(entity, Log::default());
        let mut events = EventEmitter::new();
        events.emit(Damage(1));
        events.dispatch(&mut world);
        events.emit(Damage(2));
        events.on::<Damage>(move |event, world| {
            world.get_mut::<Log>(entity).unwrap().0.push((1, event.0));
        });

        events.dispatch(&mut world);
        assert_eq!(world.get::<Log>(entity).unwrap().0, [(1, 2)]);
    }
}
