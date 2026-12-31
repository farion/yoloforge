use super::*;

#[test]
fn reasoning_inherits_independently_and_model_default_stops_inheritance() {
    let low = Reasoning::Variant { id: "low".into() };
    assert_eq!(Reasoning::Inherit.resolve(&low), &low);
    assert_eq!(
        Reasoning::ModelDefault.resolve(&low),
        &Reasoning::ModelDefault
    );
    assert_eq!(low.variant(), Some("low"));
    for value in [Reasoning::Inherit, Reasoning::ModelDefault, low] {
        assert_eq!(
            Reasoning::from_stored(value.stored().map(str::to_owned)),
            value
        );
        assert_eq!(
            serde_json::from_value::<Reasoning>(serde_json::to_value(&value).unwrap()).unwrap(),
            value
        );
    }
}
