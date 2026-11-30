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
}
