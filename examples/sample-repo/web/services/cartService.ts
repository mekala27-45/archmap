import { Cart } from '../domain/cart';

export function fetchCart(): Cart {
  return new Cart();
}
