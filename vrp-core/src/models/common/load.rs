#[cfg(test)]
#[path = "../../../tests/unit/models/common/load_test.rs"]
mod load_test;

use rosomaxa::prelude::{Float, UnwrapValue};
use std::cmp::Ordering;
use std::fmt::{Debug, Display, Formatter};
use std::iter::Sum;
use std::ops::{Add, ControlFlow, Mul, Sub};

const LOAD_DIMENSION_SIZE: usize = 8;

/// Represents a load type used to represent customer's demand or vehicle's load.
pub trait Load: Add + Sub + PartialOrd + Copy + Default + Debug + Send + Sync {
    /// Returns true if it represents a non-empty load.
    fn is_not_empty(&self) -> bool;

    /// Returns max load value.
    fn max_load(self, other: Self) -> Self;

    /// Returns true if `other` can be loaded into existing capacity.
    fn can_fit(&self, other: &Self) -> bool;

    /// Returns ratio.
    fn ratio(&self, other: &Self) -> Float;
}

/// Specifies constraints on Load operations.
pub trait LoadOps: Load + Add<Output = Self> + Sub<Output = Self> + 'static
where
    Self: Sized,
{
}

/// Represents job demand, both static and dynamic.
pub struct Demand<T: LoadOps> {
    /// Keeps static and dynamic pickup amount.
    pub pickup: (T, T),
    /// Keeps static and dynamic delivery amount.
    pub delivery: (T, T),
}

impl<T: LoadOps> Demand<T> {
    /// Returns demand type.
    pub fn get_type(&self) -> DemandType {
        match (self.delivery.0.is_not_empty(), self.pickup.0.is_not_empty()) {
            (true, false) => DemandType::Delivery,
            (false, true) => DemandType::Pickup,
            (true, true) => DemandType::Mixed,
            (false, false) if self.delivery.1.is_not_empty() && self.pickup.1.is_not_empty() => DemandType::Dynamic,
            _ => DemandType::Mixed,
        }
    }

    /// Returns true when pickup or delivery has a dynamic component.
    pub fn has_dynamic(&self) -> bool {
        self.pickup.1.is_not_empty() || self.delivery.1.is_not_empty()
    }
}

/// Defines a typical demand types.
pub enum DemandType {
    /// A static pickup type models a normal pickup job.
    Pickup,
    /// A static delivery type models a normal delivery job,
    Delivery,
    /// A dynamic type used to model a pickup and delivery job.
    Dynamic,
    /// A mixed type reflects the fact that demand is mixed that has currently no meaning.
    Mixed,
}

impl<T: LoadOps> Demand<T> {
    /// Returns capacity change as difference between pickup and delivery.
    pub fn change(&self) -> T {
        self.pickup.0 + self.pickup.1 - self.delivery.0 - self.delivery.1
    }
}

impl<T: LoadOps> Default for Demand<T> {
    fn default() -> Self {
        Self { pickup: (Default::default(), Default::default()), delivery: (Default::default(), Default::default()) }
    }
}

impl<T: LoadOps> Clone for Demand<T> {
    fn clone(&self) -> Self {
        Self { pickup: self.pickup, delivery: self.delivery }
    }
}

impl<T: LoadOps> Add for Demand<T> {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        Self {
            pickup: (self.pickup.0 + rhs.pickup.0, self.pickup.1 + rhs.pickup.1),
            delivery: (self.delivery.0 + rhs.delivery.0, self.delivery.1 + rhs.delivery.1),
        }
    }
}

impl Demand<SingleDimLoad> {
    /// Creates a normal (static) pickup demand.
    pub fn pickup(value: i32) -> Self {
        Self {
            pickup: (SingleDimLoad::new(value), SingleDimLoad::default()),
            delivery: (SingleDimLoad::default(), SingleDimLoad::default()),
        }
    }

    /// Creates a PUDO (dynamic) pickup demand.
    pub fn pudo_pickup(value: i32) -> Self {
        Self {
            pickup: (SingleDimLoad::default(), SingleDimLoad::new(value)),
            delivery: (SingleDimLoad::default(), SingleDimLoad::default()),
        }
    }

    /// Creates a normal (static) delivery demand.
    pub fn delivery(value: i32) -> Self {
        Self {
            pickup: (SingleDimLoad::default(), SingleDimLoad::default()),
            delivery: (SingleDimLoad::new(value), SingleDimLoad::default()),
        }
    }

    /// Creates a PUDO (dynamic) delivery demand.
    pub fn pudo_delivery(value: i32) -> Self {
        Self {
            pickup: (SingleDimLoad::default(), SingleDimLoad::default()),
            delivery: (SingleDimLoad::default(), SingleDimLoad::new(value)),
        }
    }
}

/// Specifies single dimensional load type.
#[derive(Clone, Copy, Debug, Default)]
pub struct SingleDimLoad {
    /// An actual load value.
    pub value: i32,
}

impl SingleDimLoad {
    /// Creates a new instance of `SingleDimLoad`.
    pub fn new(value: i32) -> Self {
        Self { value }
    }
}

impl LoadOps for SingleDimLoad {}

impl Load for SingleDimLoad {
    fn is_not_empty(&self) -> bool {
        self.value != 0
    }

    fn max_load(self, other: Self) -> Self {
        let value = self.value.max(other.value);
        Self { value }
    }

    fn can_fit(&self, other: &Self) -> bool {
        self.value >= other.value
    }

    fn ratio(&self, other: &Self) -> Float {
        // A vehicle used only for services can have zero capacity and zero demand.
        if self.value == 0 { 0. } else { self.value as Float / other.value as Float }
    }
}

impl Add for SingleDimLoad {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        let value = self.value + rhs.value;
        Self { value }
    }
}

impl Sub for SingleDimLoad {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        let value = self.value - rhs.value;
        Self { value }
    }
}

impl Ord for SingleDimLoad {
    fn cmp(&self, other: &Self) -> Ordering {
        self.value.cmp(&other.value)
    }
}

impl PartialOrd for SingleDimLoad {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Eq for SingleDimLoad {}

impl PartialEq for SingleDimLoad {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Mul<Float> for SingleDimLoad {
    type Output = Self;

    fn mul(self, value: Float) -> Self::Output {
        Self::new((self.value as Float * value).round() as i32)
    }
}

impl Display for SingleDimLoad {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.value)
    }
}

/// Specifies multi dimensional load type.
#[derive(Clone, Copy, Debug)]
pub struct MultiDimLoad {
    /// Load data.
    pub load: [i32; LOAD_DIMENSION_SIZE],
    /// Actual used size.
    pub size: usize,
}

impl MultiDimLoad {
    /// Creates a new instance of `MultiDimLoad`.
    pub fn new(data: Vec<i32>) -> Self {
        assert!(data.len() <= LOAD_DIMENSION_SIZE);

        let mut load = [0; LOAD_DIMENSION_SIZE];
        for (idx, value) in data.iter().enumerate() {
            load[idx] = *value;
        }

        Self { load, size: data.len() }
    }

    fn get(&self, idx: usize) -> i32 {
        self.load[idx]
    }

    /// Converts to vector representation.
    pub fn as_vec(&self) -> Vec<i32> {
        if self.size == 0 { vec![0] } else { self.load[..self.size].to_vec() }
    }
}

impl Load for MultiDimLoad {
    fn is_not_empty(&self) -> bool {
        self.load[..self.size].iter().any(|&value| value != 0)
    }

    fn max_load(self, other: Self) -> Self {
        let mut result = self;
        result.load.iter_mut().zip(other.load.iter()).for_each(|(left, right)| *left = (*left).max(*right));
        result.size = result.size.max(other.size);

        result
    }

    fn can_fit(&self, other: &Self) -> bool {
        self.load.iter().zip(other.load.iter()).all(|(left, right)| left >= right)
    }

    fn ratio(&self, other: &Self) -> Float {
        self.load
            .iter()
            .zip(other.load.iter())
            .fold(0., |acc, (left, right)| (*left as Float / *right as Float).max(acc))
    }
}

impl LoadOps for MultiDimLoad {}

impl Default for MultiDimLoad {
    fn default() -> Self {
        Self { load: [0; LOAD_DIMENSION_SIZE], size: 0 }
    }
}

impl Add for MultiDimLoad {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        let mut result = self;

        for (index, value) in rhs.load.iter().enumerate() {
            result.load[index] += *value;
        }

        result.size = result.size.max(rhs.size);

        result
    }
}

impl Sub for MultiDimLoad {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        let mut result = self;

        for (index, value) in rhs.load.iter().enumerate() {
            result.load[index] -= *value;
        }

        result.size = result.size.max(rhs.size);

        result
    }
}

impl PartialOrd for MultiDimLoad {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let size = self.size.max(other.size);
        (0..size)
            .try_fold(None, |acc, idx| {
                let result = self.get(idx).cmp(&other.get(idx));
                acc.map_or(ControlFlow::Continue(Some(result)), |acc| {
                    if acc != result { ControlFlow::Break(None) } else { ControlFlow::Continue(Some(result)) }
                })
            })
            .unwrap_value()
    }
}

impl Eq for MultiDimLoad {}

impl PartialEq for MultiDimLoad {
    fn eq(&self, other: &Self) -> bool {
        self.partial_cmp(other) == Some(Ordering::Equal)
    }
}

impl Mul<Float> for MultiDimLoad {
    type Output = Self;

    fn mul(self, value: Float) -> Self::Output {
        let mut result = self;

        result.load.iter_mut().for_each(|item| {
            *item = (*item as Float * value).round() as i32;
        });

        result
    }
}

impl Sum for MultiDimLoad {
    fn sum<I: Iterator<Item = MultiDimLoad>>(iter: I) -> Self {
        iter.fold(MultiDimLoad::default(), |acc, item| item + acc)
    }
}

impl Display for MultiDimLoad {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.load)
    }
}
