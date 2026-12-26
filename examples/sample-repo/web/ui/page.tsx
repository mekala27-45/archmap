import { fetchCart } from '../services/cartService';

export function renderPage() {
  return fetchCart();
}
