use gm1_lut::lab::{Frame, History, Lab};
use gm1_ui_core::{HardwareEvent, PhysicalButton, StormConfig, UiController};
use proptest::prelude::*;

proptest! {
    #[test]
    fn generated_stack_is_reproducible(settings in any::<[u8;30]>(), seed in any::<u32>(), width in 1usize..33, height in 1usize..25, packed in any::<bool>()){
        let mut lab=Lab(settings);
        lab.normalize();
        let w=2*width;
        let n=w*height*if packed{2}else{3};
        let render=||{
            let mut history=History::default();
            let mut buf=vec![0u8;n+2];
            for shot in 0..3 {
                for (i,p) in buf[1..=n].iter_mut().enumerate(){*p=(i as u32).wrapping_mul(seed).wrapping_add(shot as u32) as u8;}
                lab.process(&mut buf[1..],(w,height),packed,Frame{seed,shot,slot:1},Some(&mut history));
                assert_eq!((buf[0],buf[n+1]),(0,0));
            }
            buf
        };
        prop_assert_eq!(render(),render());
    }

    #[test]
    fn control_sequences_roundtrip(events in prop::collection::vec(any::<u8>(),1..100)){
        let mut ui=UiController::default();
        ui.handle_event(HardwareEvent::ButtonHold(PhysicalButton::Display));
        for e in events {
            let event=match e%5 {
                0=>HardwareEvent::ButtonPress(PhysicalButton::Display),
                1=>HardwareEvent::ButtonPress(PhysicalButton::DpadDown),
                2=>HardwareEvent::ButtonPress(PhysicalButton::DpadUp),
                3=>HardwareEvent::TouchPoint{x:360+e as u16,y:e as u16*2},
                _=>HardwareEvent::RearDial(e as i8)
            };
            ui.handle_event(event);
            prop_assert!(ui.lab_cursor<60);
        }
        prop_assert_eq!(StormConfig::decode(&ui.config.encode()),Some(ui.config));
    }
}
