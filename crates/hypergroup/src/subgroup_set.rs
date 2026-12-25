use hypuz_util::ti::TiMask;

use crate::{Group, GroupElementId, GroupError, GroupResult, PerFactorGroup, Subgroup};

/// Subgroup supporting efficient membership testing.
///
/// The subgroup must be trivially factorable into subgroups corresponding to
/// the factors of the overgroup. For example, if the overgroup is represented
/// as $A \times B$, then the subgroup $S$ must be represented using the
/// generating set $Q \cup R$ where $Q \subseteq A$ and $R \subseteq B$.
#[derive(Debug, Clone)]
pub struct SubgroupSet {
    /// Group that the subgroup belongs to.
    overgroup: Group,
    /// Mask for factor subgroup membership, using IDs from the factors of the
    /// overgroup.
    factor_masks: PerFactorGroup<TiMask<GroupElementId>>,
}

impl SubgroupSet {
    /// Constructs a new subgroup set, using trivially factorable generators.
    ///
    /// Returns an error if the subgroup cannot be factored according to the
    /// overgroup factors by partitioning the existing generator set. More
    /// precisely: returns an error if any generator has non-identity components
    /// in more than one factor of the overgroup.
    pub fn new(subgroup: &Subgroup) -> GroupResult<Self> {
        let overgroup = &subgroup.overgroup;
        let factors = overgroup.direct_product_decomposition();

        // Partition the generators of the subgroup among the factor groups of
        // the overgroup, converting each generator into its component in that
        // factor group.
        let mut factor_generators: PerFactorGroup<Vec<GroupElementId>> =
            factors.map_ref(|_, _| Vec::new());
        for &generator in &subgroup.generators {
            let mut nontrivial_factors =
                std::iter::zip(factors.iter_keys(), overgroup.element_to_factors(generator))
                    .filter(|&(_, elem_in_factor)| elem_in_factor != GroupElementId::IDENTITY);
            if let Some((factor, nontrivial)) = nontrivial_factors.next() {
                factor_generators[factor].push(nontrivial);
            }
            if nontrivial_factors.next().is_some() {
                return Err(GroupError::SubgroupGeneratorSpansFactors(generator));
            }
        }

        let factor_masks = factors.map_ref(|factor, factor_group| {
            let mut mask = TiMask::new_empty(factor_group.element_count());
            mask.insert(GroupElementId::IDENTITY);
            crate::orbit(
                GroupElementId::IDENTITY,
                &factor_generators[factor],
                |&e, &g| {
                    let new_elem = factor_group.compose(e, g);
                    if mask.contains(new_elem) {
                        None
                    } else {
                        mask.insert(new_elem);
                        Some(new_elem)
                    }
                },
            );
            mask
        });

        debug_assert_eq!(
            factor_masks
                .iter_values()
                .map(TiMask::len)
                .product::<usize>(),
            subgroup.element_count(),
        );

        Ok(Self {
            overgroup: overgroup.clone(),
            factor_masks,
        })
    }

    /// Returns the group that the subgroup belongs to.
    pub fn overgroup(&self) -> &Group {
        &self.overgroup
    }

    /// Returns whether the subgroup contains `elem`.
    pub fn contains(&self, elem: GroupElementId) -> bool {
        std::iter::zip(
            self.factor_masks.iter_values(),
            self.overgroup.element_to_factors(elem),
        )
        .all(|(mask, element_in_factor)| mask.contains(element_in_factor))
    }
}
